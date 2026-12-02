CREATE TYPE extension_state AS ENUM ('waiting_for_approval', 'on', 'off');

CREATE TABLE extension_installations (
    id uuid PRIMARY KEY,
    extension_id text NOT NULL UNIQUE,
    manifest jsonb NOT NULL,
    state extension_state NOT NULL,
    approved_permissions text[] NOT NULL DEFAULT '{}',
    token_hash bytea UNIQUE,
    failed_polls integer NOT NULL DEFAULT 0 CHECK (failed_polls >= 0),
    polled_at timestamptz,
    installed_by uuid REFERENCES users (id) ON DELETE SET NULL,
    approved_by uuid REFERENCES users (id) ON DELETE SET NULL,
    installed_at timestamptz NOT NULL,
    approved_at timestamptz,
    updated_at timestamptz NOT NULL,
    CHECK ((state = 'waiting_for_approval') = (approved_at IS NULL))
);

CREATE TABLE extension_values (
    installation_id uuid NOT NULL REFERENCES extension_installations (id) ON DELETE CASCADE,
    key text NOT NULL,
    value jsonb NOT NULL,
    updated_at timestamptz NOT NULL,
    PRIMARY KEY (installation_id, key)
);

CREATE TABLE extension_deliveries (
    id uuid PRIMARY KEY,
    installation_id uuid NOT NULL REFERENCES extension_installations (id) ON DELETE CASCADE,
    event_id uuid NOT NULL,
    path text NOT NULL,
    body text NOT NULL,
    attempts integer NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    next_attempt_at timestamptz NOT NULL,
    locked_until timestamptz,
    last_status smallint,
    delivered_at timestamptz,
    abandoned_at timestamptz,
    created_at timestamptz NOT NULL,
    UNIQUE (installation_id, event_id)
);

CREATE INDEX extension_deliveries_due ON extension_deliveries (next_attempt_at)
    WHERE delivered_at IS NULL AND abandoned_at IS NULL;

CREATE TABLE extension_schedule_runs (
    installation_id uuid NOT NULL REFERENCES extension_installations (id) ON DELETE CASCADE,
    name text NOT NULL,
    ran_through timestamptz NOT NULL,
    PRIMARY KEY (installation_id, name)
);
