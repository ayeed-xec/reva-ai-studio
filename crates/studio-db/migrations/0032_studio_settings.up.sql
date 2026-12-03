CREATE TABLE studio_secrets (
    name text PRIMARY KEY CHECK (name <> ''),
    nonce bytea NOT NULL,
    sealed bytea NOT NULL,
    set_at timestamptz NOT NULL,
    set_by uuid NOT NULL REFERENCES users (id)
);

CREATE TABLE studio_settings (
    name text PRIMARY KEY CHECK (name <> ''),
    value jsonb NOT NULL,
    saved_at timestamptz NOT NULL,
    saved_by uuid NOT NULL REFERENCES users (id)
);

INSERT INTO role_permissions (role_id, permission)
SELECT id, 'settings.manage' FROM roles WHERE key = 'admin'
ON CONFLICT DO NOTHING;
