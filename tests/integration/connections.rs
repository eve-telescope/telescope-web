//! Connecting an app to one network: the app's request, the pilot's login
//! and choice, the token the app fetches and what that token may do.

use serde_json::{Value, json};

use crate::common::factories::{NewUser, User};
use crate::common::{APP_URL, TestApp, TestResponse, assert_json_eq};
use crate::eve_login::{callback, esi_knows_the_pilot, start};

/// The pilot the mock SSO signs in.
async fn pilot(app: &TestApp) -> User {
    esi_knows_the_pilot(app);
    app.sso.sign_in_as(90_000_001, "Test Pilot", "owner-hash-1");
    app.create_user(NewUser {
        character_id: Some(90_000_001),
        ..NewUser::default()
    })
    .await
}

/// The app asks to connect; answers the link's path and the app's code.
async fn ask(app: &TestApp) -> (String, String) {
    let response = app
        .post_json("", "/api/connections", &json!({ "name": "Standing Bot" }))
        .await;
    response.assert_status(201);
    let body = response.json();
    let url = body["url"].as_str().expect("a url").to_owned();
    let code = body["code"].as_str().expect("a code").to_owned();
    assert_json_eq(
        &json!({ "url": url, "code": code, "expires_in": 600 }),
        &body,
    );
    let path = url.strip_prefix(APP_URL).expect("a link to the site");
    assert!(path.starts_with("/eve?connect="), "{path}");
    (path.to_owned(), code)
}

/// The pilot logs in through the link; answers the page's `connect` prop.
async fn log_in(app: &TestApp, path: &str) -> Value {
    let (state, cookie) = start(app, path).await;
    let response = callback(app, &state, &cookie).await;
    response.assert_status(200);
    assert!(response.cookie("telescope_session").is_none());
    let body = response.json();
    assert_json_eq(
        &json!({
            "name": "Telescope",
            "auth": { "user": null },
            "appVersion": "v0.5.1",
            "connect": body["connect"],
            "characterName": "Test Pilot",
        }),
        &body,
    );
    body["connect"].clone()
}

fn approval(connect: &Value) -> &str {
    connect["approval"].as_str().expect("an approval code")
}

async fn approve(app: &TestApp, approval: &str, body: &Value) -> TestResponse {
    app.post_json(approval, "/api/connections/approve", body)
        .await
}

async fn poll(app: &TestApp, code: &str) -> TestResponse {
    app.post_json("", "/api/connections/token", &json!({ "code": code }))
        .await
}

/// A connected app: its token.
async fn connect(app: &TestApp, network: i64) -> String {
    let (path, code) = ask(app).await;
    let connect = log_in(app, &path).await;
    approve(app, approval(&connect), &json!({ "network_id": network }))
        .await
        .assert_status(200);
    let response = poll(app, &code).await;
    response.assert_status(200);
    response.json()["token"]
        .as_str()
        .expect("a token")
        .to_owned()
}

#[tokio::test]
async fn an_app_gets_a_token_once_the_pilot_approved() {
    let app = TestApp::new().await;
    let user = pilot(&app).await;
    let network = app.create_network("Home Defense", user.id).await;
    app.grant_owner(network, &user).await;
    let (path, code) = ask(&app).await;

    let pending = poll(&app, &code).await;
    pending.assert_status(202);
    assert_json_eq(&json!({ "status": "pending" }), &pending.json());

    let connect = log_in(&app, &path).await;
    assert_json_eq(
        &json!({
            "name": "Standing Bot",
            "approval": connect["approval"],
            "networks": [{ "id": network, "name": "Home Defense" }],
        }),
        &connect,
    );
    poll(&app, &code).await.assert_status(202);

    let approved = approve(&app, approval(&connect), &json!({ "network_id": network })).await;
    approved.assert_status(200);
    assert_json_eq(&json!({ "message": "Connected" }), &approved.json());

    let answer = poll(&app, &code).await;
    answer.assert_status(200);
    let body = answer.json();
    assert_json_eq(
        &json!({
            "token": body["token"],
            "network": { "id": network, "name": "Home Defense" },
        }),
        &body,
    );
    let row = app
        .row("personal_access_tokens", 1)
        .await
        .expect("the token");
    assert_eq!(row["name"], "Standing Bot");
    assert_eq!(row["tokenable_id"], user.id);
    assert_eq!(row["abilities"], format!("[\"network-access:{network}\"]"));

    // Handed out once, and the link is used up.
    let again = poll(&app, &code).await;
    again.assert_status(410);
    assert_json_eq(
        &json!({ "message": "This connection has expired." }),
        &again.json(),
    );
    app.get(&path).await.assert_status(419);
    assert_eq!(app.count("connections").await, 0);
}

#[tokio::test]
async fn the_token_only_opens_the_access_list_of_its_network() {
    let app = TestApp::new().await;
    let user = pilot(&app).await;
    let network = app.create_network("Home Defense", user.id).await;
    app.grant_owner(network, &user).await;
    let other = app.create_network("Other", user.id).await;
    let other_row = app.grant_owner(other, &user).await;
    let token = connect(&app, network).await;

    let access = format!("/api/networks/{network}/access");
    let body = json!({
        "accessible_type": "character", "accessible_id": 90_000_055,
        "accessible_name": "New Pilot", "permission": "member",
    });
    let added = app.post_json(&token, &access, &body).await;
    added.assert_status(201);
    let row = format!("{access}/{}", added.json()["id"]);
    app.get_json(&token, &access).await.assert_status(200);
    app.delete_json(&token, &row).await.assert_status(200);

    let others = format!("/api/networks/{other}/access");
    app.get_json(&token, &others).await.assert_status(403);
    app.post_json(&token, &others, &body)
        .await
        .assert_status(403);
    app.delete_json(&token, &format!("{others}/{other_row}"))
        .await
        .assert_status(403);
    for path in [
        "/api/user".to_owned(),
        "/api/networks".to_owned(),
        format!("/api/networks/{network}"),
        format!("/api/networks/{network}/entries"),
        format!("/api/networks/{network}/scans"),
        "/api/search?query=pilot".to_owned(),
        format!("/broadcasting/auth?channel_name=private-intel-network.{network}&socket_id=1.2"),
    ] {
        app.get_json(&token, &path).await.assert_status(403);
    }
    app.post_json(&token, "/api/tokens", &json!({ "name": "More" }))
        .await
        .assert_status(403);
    app.delete_json(&token, &format!("/api/networks/{network}"))
        .await
        .assert_status(403);
}

/// The token is worth nothing once its pilot no longer manages the network.
#[tokio::test]
async fn the_token_ends_with_the_pilots_role() {
    let app = TestApp::new().await;
    let user = pilot(&app).await;
    let owner = app.user().await;
    let network = app.create_network("Home Defense", owner.id).await;
    app.grant_user(network, &user, "manager").await;
    let token = connect(&app, network).await;
    let access = format!("/api/networks/{network}/access");
    app.get_json(&token, &access).await.assert_status(200);
    sqlx::query("update network_access set permission = 'member'")
        .execute(&app.pool)
        .await
        .expect("the pilot is demoted");
    app.get_json(&token, &access).await.assert_status(403);
}

#[tokio::test]
async fn an_app_can_revoke_its_own_token() {
    let app = TestApp::new().await;
    let user = pilot(&app).await;
    let network = app.create_network("Home Defense", user.id).await;
    app.grant_owner(network, &user).await;
    let desktop = app.token(&user).await;
    let token = connect(&app, network).await;
    let revoked = app.delete_json(&token, "/api/connections/token").await;
    revoked.assert_status(200);
    assert_json_eq(&json!({ "message": "Token revoked" }), &revoked.json());
    app.get_json(&token, &format!("/api/networks/{network}/access"))
        .await
        .assert_status(401);
    // Not a way to sign a desktop client out.
    app.delete_json(&desktop, "/api/connections/token")
        .await
        .assert_status(403);
    app.get_json(&desktop, "/api/user").await.assert_status(200);
}

#[tokio::test]
async fn the_pilot_can_create_a_network_for_the_app() {
    let app = TestApp::new().await;
    let user = pilot(&app).await;
    let (path, code) = ask(&app).await;
    let connect = log_in(&app, &path).await;
    assert_eq!(connect["networks"], json!([]));
    approve(
        &app,
        approval(&connect),
        &json!({ "network_name": "Corp Intel" }),
    )
    .await
    .assert_status(200);
    assert_eq!(
        poll(&app, &code).await.json()["network"],
        json!({ "id": 1, "name": "Corp Intel" })
    );
    let network = app.row("intel_networks", 1).await.expect("the network");
    assert_eq!(network["owner_id"], user.id);
    let access = app.row("network_access", 1).await.expect("the owner row");
    assert_eq!(access["accessible_id"], user.character_id);
    assert_eq!(access["permission"], "manager");
    assert_eq!(access["is_owner"], true);
}

/// Only managed networks are offered, and only those can be approved.
#[tokio::test]
async fn a_network_the_pilot_does_not_manage_cannot_be_connected() {
    let app = TestApp::new().await;
    let user = pilot(&app).await;
    let owner = app.user().await;
    let network = app.create_network("Not Mine", owner.id).await;
    app.grant_user(network, &user, "member").await;
    let (path, code) = ask(&app).await;
    let connect = log_in(&app, &path).await;
    assert_eq!(connect["networks"], json!([]));
    approve(&app, approval(&connect), &json!({ "network_id": network }))
        .await
        .assert_status(403);
    let missing = approve(&app, approval(&connect), &json!({})).await;
    missing.assert_status(422);
    poll(&app, &code).await.assert_status(202);
}

#[tokio::test]
async fn a_connection_expires_after_ten_minutes() {
    let app = TestApp::new().await;
    let user = pilot(&app).await;
    let network = app.create_network("Home Defense", user.id).await;
    app.grant_owner(network, &user).await;
    let (path, code) = ask(&app).await;
    let connect = log_in(&app, &path).await;
    sqlx::query("update connections set expires_at = $1")
        .bind(app.now())
        .execute(&app.pool)
        .await
        .expect("the connection expires");
    app.get(&path).await.assert_status(419);
    approve(&app, approval(&connect), &json!({ "network_id": network }))
        .await
        .assert_status(410);
    poll(&app, &code).await.assert_status(410);
    // The next request clears it.
    ask(&app).await;
    assert_eq!(app.count("connections").await, 1);
}

#[tokio::test]
async fn made_up_codes_get_nowhere() {
    let app = TestApp::new().await;
    ask(&app).await;
    app.get("/eve?connect=made-up").await.assert_status(419);
    approve(&app, "made-up", &json!({ "network_id": 1 }))
        .await
        .assert_status(410);
    poll(&app, "made-up").await.assert_status(410);
    app.post_json("", "/api/connections", &json!({}))
        .await
        .assert_status(422);
}
