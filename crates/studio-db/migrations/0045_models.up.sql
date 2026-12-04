CREATE TYPE models_source AS ENUM ('hugging_face', 'upload');
CREATE TYPE models_state AS ENUM ('downloading', 'uploading', 'checking', 'ready', 'failed');
CREATE TYPE models_engine_state AS ENUM ('starting', 'running', 'stopped', 'failed');
CREATE TYPE models_audience AS ENUM ('researchers', 'everyone');
CREATE TYPE models_request_state AS ENUM ('waiting', 'copying', 'approved', 'published', 'declined', 'withdrawn', 'unpublished');

CREATE TABLE models_entries (
    id uuid PRIMARY KEY,
    owner_id uuid NOT NULL,
    name text NOT NULL CHECK (name <> ''),
    slug text NOT NULL CHECK (slug <> ''),
    source models_source NOT NULL,
    repository text,
    revision text,
    state models_state NOT NULL,
    problem text,
    bytes bigint NOT NULL CHECK (bytes >= 0),
    architecture text,
    gpu_gib integer,
    checks jsonb NOT NULL DEFAULT '[]',
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    UNIQUE (owner_id, slug),
    CHECK ((source = 'hugging_face') = (repository IS NOT NULL))
);

CREATE INDEX models_entries_owner_idx ON models_entries (owner_id);

CREATE TABLE models_files (
    model_id uuid NOT NULL REFERENCES models_entries (id) ON DELETE CASCADE,
    path text NOT NULL CHECK (path <> ''),
    bytes bigint NOT NULL CHECK (bytes >= 0),
    received bigint NOT NULL DEFAULT 0 CHECK (received >= 0 AND received <= bytes),
    PRIMARY KEY (model_id, path)
);

CREATE TABLE models_engines (
    id uuid PRIMARY KEY,
    model_id uuid NOT NULL REFERENCES models_entries (id) ON DELETE CASCADE,
    owner_id uuid NOT NULL,
    booking_id uuid NOT NULL,
    slice text NOT NULL,
    namespace text NOT NULL,
    workload text NOT NULL,
    served_name text NOT NULL,
    state models_engine_state NOT NULL,
    address text,
    problem text,
    started_at timestamptz NOT NULL,
    ends_at timestamptz NOT NULL,
    stopped_at timestamptz
);

CREATE UNIQUE INDEX models_engines_one_live_per_booking_idx
    ON models_engines (booking_id) WHERE state IN ('starting', 'running');
CREATE UNIQUE INDEX models_engines_one_live_per_model_idx
    ON models_engines (model_id) WHERE state IN ('starting', 'running');
CREATE INDEX models_engines_owner_idx ON models_engines (owner_id, state);

CREATE TABLE models_requests (
    id uuid PRIMARY KEY,
    model_id uuid NOT NULL REFERENCES models_entries (id) ON DELETE RESTRICT,
    owner_id uuid NOT NULL,
    name text NOT NULL CHECK (name <> ''),
    served_name text NOT NULL CHECK (served_name <> ''),
    source text NOT NULL,
    licence text NOT NULL,
    audience models_audience NOT NULL,
    reason text NOT NULL,
    state models_request_state NOT NULL,
    tier text NOT NULL,
    note text,
    problem text,
    copy_workload text,
    decided_by uuid,
    decided_at timestamptz,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL
);

CREATE UNIQUE INDEX models_requests_one_open_per_model_idx
    ON models_requests (model_id) WHERE state IN ('waiting', 'copying', 'approved', 'published');
CREATE UNIQUE INDEX models_requests_one_served_name_idx
    ON models_requests (served_name) WHERE state IN ('waiting', 'copying', 'approved', 'published');
CREATE INDEX models_requests_state_idx ON models_requests (state, created_at);

CREATE TABLE models_events (
    id uuid PRIMARY KEY,
    model_id uuid NOT NULL,
    request_id uuid,
    actor_id uuid,
    action text NOT NULL,
    detail text NOT NULL,
    at timestamptz NOT NULL
);

CREATE INDEX models_events_model_idx ON models_events (model_id, at);

INSERT INTO role_permissions (role_id, permission)
SELECT roles.id, granted.permission
FROM (VALUES
    ('researcher', 'models.own'),
    ('admin', 'models.own'),
    ('admin', 'models.review')
) AS granted (role_key, permission)
JOIN roles ON roles.key = granted.role_key
ON CONFLICT DO NOTHING;

INSERT INTO notifications_templates (id, topic, subject, body, created_at, updated_at)
VALUES
    (gen_random_uuid(), 'models.request_decided', 'Your model {{model}}: {{decision}}',
     'Your request to share the model {{model}} with others was {{decision}}. {{detail}}', now(), now())
ON CONFLICT (topic) DO NOTHING;
