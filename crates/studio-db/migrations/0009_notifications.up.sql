CREATE TYPE notifications_channel AS ENUM ('email', 'teams', 'muted');

CREATE TABLE notifications_preferences (
    user_id uuid PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    channel notifications_channel NOT NULL,
    teams_channel text,
    quiet_from smallint CHECK (quiet_from BETWEEN 0 AND 1439),
    quiet_until smallint CHECK (quiet_until BETWEEN 0 AND 1439),
    utc_offset_minutes smallint NOT NULL CHECK (utc_offset_minutes BETWEEN -720 AND 840),
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    CHECK ((channel = 'teams') = (teams_channel IS NOT NULL)),
    CHECK ((quiet_from IS NULL) = (quiet_until IS NULL)),
    CHECK (quiet_from IS NULL OR quiet_from <> quiet_until)
);

CREATE TABLE notifications_templates (
    id uuid PRIMARY KEY,
    topic text NOT NULL UNIQUE CHECK (topic ~ '^[a-z][a-z0-9]*\.[a-z][a-z0-9_]*$'),
    subject text NOT NULL CHECK (subject <> ''),
    body text NOT NULL CHECK (body <> ''),
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL
);

CREATE TYPE notifications_delivery_state AS ENUM ('queued', 'retrying', 'delivered', 'failed');

CREATE TABLE notifications_deliveries (
    id uuid PRIMARY KEY,
    recipient_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    recipient_name text NOT NULL,
    topic text NOT NULL,
    reference text NOT NULL,
    facts jsonb NOT NULL,
    channel notifications_channel NOT NULL CHECK (channel <> 'muted'),
    address text,
    state notifications_delivery_state NOT NULL,
    attempts integer NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    last_error text,
    subject text,
    deliver_after timestamptz NOT NULL,
    delivered_at timestamptz,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    UNIQUE (recipient_id, topic, reference),
    CHECK (address IS NOT NULL OR state = 'failed'),
    CHECK ((state = 'delivered') = (delivered_at IS NOT NULL))
);

CREATE INDEX notifications_deliveries_created_at ON notifications_deliveries (created_at);
