CREATE TABLE devices (
    id TEXT PRIMARY KEY,
    role TEXT NOT NULL CHECK (role IN ('host','mobile')),
    public_key TEXT NOT NULL,
    name TEXT NOT NULL,
    token_hash BLOB NOT NULL,
    created_at INTEGER NOT NULL,
    revoked_at INTEGER
);

CREATE TABLE pairing_codes (
    handle TEXT PRIMARY KEY,
    code_hash BLOB NOT NULL,
    host_id TEXT NOT NULL UNIQUE REFERENCES devices(id),
    expires_at INTEGER NOT NULL,
    attempts INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX codes_expiry ON pairing_codes(expires_at);

CREATE TABLE pairings (
    id TEXT PRIMARY KEY,
    host_id TEXT NOT NULL REFERENCES devices(id),
    mobile_id TEXT NOT NULL REFERENCES devices(id),
    host_ok INTEGER NOT NULL DEFAULT 0,
    mobile_ok INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    expires_at INTEGER,
    revoked_at INTEGER
);
CREATE UNIQUE INDEX live_pair ON pairings(host_id, mobile_id) WHERE revoked_at IS NULL;
CREATE INDEX mobile_pairs ON pairings(mobile_id) WHERE revoked_at IS NULL;
CREATE INDEX pending_expiry ON pairings(expires_at) WHERE expires_at IS NOT NULL;

CREATE TABLE push_tokens (
    device_id TEXT PRIMARY KEY REFERENCES devices(id),
    token TEXT NOT NULL UNIQUE,
    updated_at INTEGER NOT NULL,
    last_push INTEGER
);
PRAGMA user_version = 1;
