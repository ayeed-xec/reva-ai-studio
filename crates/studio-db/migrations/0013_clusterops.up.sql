CREATE TYPE clusterops_risk AS ENUM ('normal', 'high');

CREATE TYPE clusterops_outcome AS ENUM ('done', 'partly_done', 'failed', 'dry_run');

CREATE TABLE clusterops_actions (
    id uuid PRIMARY KEY,
    actor uuid NOT NULL REFERENCES users (id),
    kind text NOT NULL CHECK (kind <> ''),
    target text NOT NULL CHECK (target <> ''),
    reason text NOT NULL CHECK (char_length(reason) BETWEEN 1 AND 500),
    risk clusterops_risk NOT NULL,
    before jsonb NOT NULL,
    after jsonb NOT NULL,
    outcome clusterops_outcome NOT NULL,
    detail text NOT NULL,
    created_at timestamptz NOT NULL
);

CREATE INDEX clusterops_actions_newest ON clusterops_actions (created_at DESC, id DESC);

CREATE TABLE clusterops_runbook_runs (
    id uuid PRIMARY KEY,
    runbook text NOT NULL CHECK (runbook <> ''),
    subject text NOT NULL CHECK (subject <> ''),
    reason text NOT NULL CHECK (char_length(reason) BETWEEN 1 AND 500),
    started_by uuid NOT NULL REFERENCES users (id),
    steps_done smallint NOT NULL DEFAULT 0 CHECK (steps_done >= 0),
    step_count smallint NOT NULL CHECK (step_count > 0),
    updated_by uuid NOT NULL REFERENCES users (id),
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    CHECK (steps_done <= step_count)
);

CREATE INDEX clusterops_runbook_runs_newest ON clusterops_runbook_runs (created_at DESC, id DESC);
