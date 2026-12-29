-- An app asking for access to one network (src/connections.rs): created by
-- the app, approved by a pilot who logs in through its link, gone once the
-- app fetched its token. Codes are stored as their SHA-256.
create table connections (
    id bigserial primary key,
    -- What the app calls itself, shown to the pilot.
    name text not null,
    link_code char(64) not null unique,
    app_code char(64) not null unique,
    -- Set when a pilot logged in through the link.
    approval_code char(64) unique,
    user_id bigint references users (id) on delete cascade,
    -- Set when that pilot approved.
    intel_network_id bigint references intel_networks (id) on delete cascade,
    expires_at timestamptz not null,
    created_at timestamptz not null
);
