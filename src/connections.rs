//! Connecting an app (the standing bot) to one network, without anyone
//! copying a token.
//!
//! 1. The app calls `POST /api/connections` with its name. It gets a link
//!    for the pilot and a code of its own.
//! 2. The pilot opens the link (`/eve?connect=<code>`) and logs in with
//!    EVE. The callback page shows who asks and the networks the pilot
//!    manages (`props`).
//! 3. The page sends the choice to `POST /api/connections/approve`, with a
//!    code only that page has. No cookie is involved.
//! 4. The app polls `POST /api/connections/token` with its code and gets a
//!    token, once. It works for the access list of that network and
//!    nothing else (`tokens::AccessCaller`), as long as the pilot manages
//!    the network.
//!
//! `DELETE /api/connections/token` revokes the token that calls it.

use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::http::request::Parts;
use axum::response::{IntoResponse, Response};
use serde_json::{Value, json};
use sqlx::PgPool;
use time::{Duration, OffsetDateTime};

use crate::auth::tokens::{self, AccessCaller, Scope, hash, random_string};
use crate::input::Input;
use crate::intel::networks;
use crate::intel::permission::{self, Permission};
use crate::models::{USER_COLUMNS, User};
use crate::server::AppState;
use crate::server::errors;
use crate::validation::{Validator, integer};

/// How long the pilot has to log in and approve.
const LIFETIME: Duration = Duration::minutes(10);

fn expired() -> Response {
    errors::json_error(StatusCode::GONE, "This connection has expired.")
}

/// `POST /api/connections`: a new request to connect. Clears the expired
/// ones on the way.
pub async fn store(State(state): State<AppState>, input: Input) -> Result<Response, Response> {
    let now = state.clock.now();
    let mut validator = Validator::new(&input, now);
    validator.field("name").required().string().max(100);
    validator.finish()?;
    let name = input.str("name").expect("a validated name");

    sqlx::query("delete from connections where expires_at <= $1")
        .bind(now)
        .execute(&state.pool)
        .await
        .map_err(errors::server_error)?;
    let link_code = random_string(32);
    let app_code = random_string(40);
    sqlx::query(
        "insert into connections (name, link_code, app_code, expires_at, created_at)
         values ($1, $2, $3, $4, $5)",
    )
    .bind(name)
    .bind(hash(&link_code))
    .bind(hash(&app_code))
    .bind(now + LIFETIME)
    .bind(now)
    .execute(&state.pool)
    .await
    .map_err(errors::server_error)?;
    let body = json!({
        "url": state.config.url(&format!("/eve?connect={link_code}")),
        "code": app_code,
        "expires_in": LIFETIME.whole_seconds(),
    });
    Ok((StatusCode::CREATED, Json(body)).into_response())
}

/// Whether a link still waits for a pilot.
pub async fn is_open(pool: &PgPool, link_code: &str, now: OffsetDateTime) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        "select exists (select 1 from connections
         where link_code = $1 and expires_at > $2 and intel_network_id is null)",
    )
    .bind(hash(link_code))
    .bind(now)
    .fetch_one(pool)
    .await
}

/// The `connect` prop of the page a pilot sees after logging in through a
/// link: who asks, the networks to choose from and the code to approve
/// with. `None` when the link is used or expired.
pub async fn props(
    pool: &PgPool,
    link_code: &str,
    user: &User,
    now: OffsetDateTime,
) -> sqlx::Result<Option<Value>> {
    let approval = random_string(40);
    let name: Option<String> = sqlx::query_scalar(
        "update connections set user_id = $2, approval_code = $3
         where link_code = $1 and expires_at > $4 and intel_network_id is null
         returning name",
    )
    .bind(hash(link_code))
    .bind(user.id)
    .bind(hash(&approval))
    .bind(now)
    .fetch_optional(pool)
    .await?;
    let Some(name) = name else {
        return Ok(None);
    };
    let networks: Vec<(i64, String)> = sqlx::query_as(
        "select n.id, n.name from intel_networks n
         where exists (select 1 from network_access a
             where a.intel_network_id = n.id and a.accessible_id = any($1)
               and a.permission = 'manager' and (a.expires_at is null or a.expires_at > $2))
         order by n.id",
    )
    .bind(user.accessible_ids())
    .bind(now)
    .fetch_all(pool)
    .await?;
    let networks: Vec<Value> = networks
        .into_iter()
        .map(|(id, name)| json!({ "id": id, "name": name }))
        .collect();
    Ok(Some(
        json!({ "name": name, "approval": approval, "networks": networks }),
    ))
}

/// `POST /api/connections/approve`, with the page's code as the bearer:
/// connects the app to `network_id`, or to a new network `network_name`.
pub async fn approve(
    State(state): State<AppState>,
    Approval(code): Approval,
    input: Input,
) -> Result<Response, Response> {
    let now = state.clock.now();
    let user: User = sqlx::query_as(sqlx::AssertSqlSafe(format!(
        "select {USER_COLUMNS} from users where id = (select user_id from connections
         where approval_code = $1 and expires_at > $2 and intel_network_id is null)"
    )))
    .bind(hash(&code))
    .bind(now)
    .fetch_optional(&state.pool)
    .await
    .map_err(errors::server_error)?
    .ok_or_else(expired)?;

    let mut validator = Validator::new(&input, now);
    if input.has("network_name") {
        validator.field("network_name").required().string().max(255);
    } else {
        validator.field("network_id").required().integer();
    }
    validator.finish()?;

    let mut transaction = state.pool.begin().await.map_err(errors::server_error)?;
    let network = match input.str("network_name") {
        Some(name) => {
            networks::create(&mut transaction, &user, name, now)
                .await
                .map_err(errors::server_error)?
                .0
        }
        None => {
            let id = input
                .get("network_id")
                .and_then(integer)
                .expect("a validated id");
            permission::require(&state.pool, id, &user, Permission::Manager, now).await?;
            id
        }
    };
    let updated = sqlx::query(
        "update connections set intel_network_id = $2
         where approval_code = $1 and intel_network_id is null",
    )
    .bind(hash(&code))
    .bind(network)
    .execute(&mut *transaction)
    .await
    .map_err(errors::server_error)?;
    // Approved twice at once: the second one creates nothing.
    if updated.rows_affected() == 0 {
        return Err(expired());
    }
    transaction.commit().await.map_err(errors::server_error)?;
    Ok(Json(json!({ "message": "Connected" })).into_response())
}

/// `POST /api/connections/token`: 202 until the pilot approved, then the
/// token and its network, once.
pub async fn token(State(state): State<AppState>, input: Input) -> Result<Response, Response> {
    let now = state.clock.now();
    let mut validator = Validator::new(&input, now);
    validator.field("code").required().string().max(255);
    validator.finish()?;
    let code = hash(input.str("code").expect("a validated code"));

    let mut transaction = state.pool.begin().await.map_err(errors::server_error)?;
    let approved: Option<(String, i64, i64, String)> = sqlx::query_as(
        "delete from connections c using intel_networks n
         where c.app_code = $1 and c.expires_at > $2 and n.id = c.intel_network_id
         returning c.name, c.user_id, n.id, n.name",
    )
    .bind(&code)
    .bind(now)
    .fetch_optional(&mut *transaction)
    .await
    .map_err(errors::server_error)?;
    let Some((name, user_id, network_id, network_name)) = approved else {
        let waiting: bool = sqlx::query_scalar(
            "select exists (select 1 from connections where app_code = $1 and expires_at > $2)",
        )
        .bind(&code)
        .bind(now)
        .fetch_one(&mut *transaction)
        .await
        .map_err(errors::server_error)?;
        return if waiting {
            Ok((StatusCode::ACCEPTED, Json(json!({ "status": "pending" }))).into_response())
        } else {
            Err(expired())
        };
    };
    let (_, token) = tokens::create(
        &mut *transaction,
        user_id,
        &name,
        Scope::NetworkAccess(network_id),
        now,
    )
    .await
    .map_err(errors::server_error)?;
    transaction.commit().await.map_err(errors::server_error)?;
    Ok(Json(json!({
        "token": token,
        "network": { "id": network_id, "name": network_name },
    }))
    .into_response())
}

/// `DELETE /api/connections/token`: the app disconnects.
pub async fn revoke(
    State(state): State<AppState>,
    caller: AccessCaller,
) -> Result<Response, Response> {
    if caller.scope == Scope::Everything {
        return Err(errors::forbidden());
    }
    sqlx::query("delete from personal_access_tokens where id = $1")
        .bind(caller.token_id)
        .execute(&state.pool)
        .await
        .map_err(errors::server_error)?;
    Ok(Json(json!({ "message": "Token revoked" })).into_response())
}

/// The approval code of the page, sent as the bearer token.
pub struct Approval(String);

impl<S: Sync> axum::extract::FromRequestParts<S> for Approval {
    type Rejection = Response;

    async fn from_request_parts(parts: &mut Parts, _: &S) -> Result<Self, Response> {
        tokens::bearer(parts)
            .map(Self)
            .ok_or_else(errors::unauthenticated)
    }
}
