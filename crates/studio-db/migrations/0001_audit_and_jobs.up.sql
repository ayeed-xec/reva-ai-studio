CREATE TABLE audit_events (
    id uuid PRIMARY KEY,
    request_id text NOT NULL,
    actor_id uuid,
    method text NOT NULL,
    path text NOT NULL,
    plugin text,
    status smallint,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL
);

CREATE INDEX audit_events_request_id ON audit_events (request_id);
CREATE INDEX audit_events_created_at ON audit_events (created_at);

CREATE TYPE job_state AS ENUM ('queued', 'running', 'succeeded', 'failed');

CREATE TABLE jobs (
    id uuid PRIMARY KEY,
    kind text NOT NULL,
    idempotency_key text NOT NULL,
    payload jsonb NOT NULL,
    state job_state NOT NULL DEFAULT 'queued',
    attempts integer NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    max_attempts integer NOT NULL CHECK (max_attempts > 0),
    run_at timestamptz NOT NULL,
    locked_until timestamptz,
    last_error text,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    UNIQUE (kind, idempotency_key)
);

CREATE INDEX jobs_due ON jobs (run_at) WHERE state IN ('queued', 'running');
