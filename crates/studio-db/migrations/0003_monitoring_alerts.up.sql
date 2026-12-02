CREATE TYPE monitoring_rule AS ENUM ('gpu_temperature', 'first_token_latency');

CREATE TABLE monitoring_alerts (
    id uuid PRIMARY KEY,
    rule monitoring_rule NOT NULL,
    subject text NOT NULL CHECK (subject <> ''),
    threshold double precision NOT NULL,
    latest_value double precision NOT NULL,
    peak_value double precision NOT NULL CHECK (peak_value >= latest_value),
    fired_at timestamptz NOT NULL,
    last_seen_at timestamptz NOT NULL CHECK (last_seen_at >= fired_at),
    resolved_at timestamptz CHECK (resolved_at >= fired_at),
    acknowledged_by uuid,
    acknowledged_at timestamptz,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    CHECK ((acknowledged_by IS NULL) = (acknowledged_at IS NULL))
);

CREATE UNIQUE INDEX monitoring_alerts_one_open ON monitoring_alerts (rule, subject) WHERE resolved_at IS NULL;

CREATE TABLE monitoring_rule_checks (
    rule monitoring_rule PRIMARY KEY,
    checked_at timestamptz NOT NULL,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL
);
