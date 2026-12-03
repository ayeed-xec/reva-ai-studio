CREATE TABLE gateway_access_keys (
    id uuid PRIMARY KEY,
    token_hash bytea NOT NULL UNIQUE CHECK (length(token_hash) = 32),
    user_id uuid NOT NULL,
    name text NOT NULL CHECK (name <> '' AND length(name) <= 60),
    expires_at timestamptz NOT NULL,
    revoked_at timestamptz,
    last_used_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX gateway_access_keys_user_id_idx ON gateway_access_keys (user_id, expires_at);
