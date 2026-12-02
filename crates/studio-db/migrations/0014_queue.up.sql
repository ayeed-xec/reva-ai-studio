CREATE TYPE queue_job_state AS ENUM ('waiting', 'running', 'succeeded', 'failed', 'stopped');
CREATE TYPE queue_window_state AS ENUM ('requested', 'approved', 'declined');

CREATE TABLE queue_jobs (
    id uuid PRIMARY KEY,
    owner_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name text NOT NULL CHECK (name <> ''),
    image text NOT NULL CHECK (image <> ''),
    command text[] NOT NULL CHECK (cardinality(command) > 0),
    gpu_shares integer NOT NULL CHECK (gpu_shares > 0),
    max_run_hours integer NOT NULL CHECK (max_run_hours > 0),
    checkpoint_dir text NOT NULL CHECK (checkpoint_dir <> ''),
    namespace text NOT NULL CHECK (namespace <> ''),
    attempt integer NOT NULL CHECK (attempt > 0),
    job_spec jsonb NOT NULL,
    state queue_job_state NOT NULL,
    outcome text,
    queued_at timestamptz NOT NULL,
    started_at timestamptz,
    finished_at timestamptz,
    updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX queue_jobs_owner_idx ON queue_jobs (owner_id, queued_at DESC);
CREATE INDEX queue_jobs_waiting_idx ON queue_jobs (queued_at) WHERE state = 'waiting';
CREATE UNIQUE INDEX queue_jobs_one_live_per_folder_idx ON queue_jobs (checkpoint_dir)
    WHERE state IN ('waiting', 'running');

CREATE TABLE queue_windows (
    id uuid PRIMARY KEY,
    requester_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    starts_at timestamptz NOT NULL,
    ends_at timestamptz NOT NULL CHECK (ends_at > starts_at),
    gpu_shares integer NOT NULL CHECK (gpu_shares > 1),
    reason text NOT NULL CHECK (reason <> ''),
    state queue_window_state NOT NULL,
    decided_by uuid REFERENCES users (id) ON DELETE SET NULL,
    decided_at timestamptz,
    created_at timestamptz NOT NULL,
    CHECK ((state = 'requested') = (decided_at IS NULL))
);

CREATE INDEX queue_windows_requester_idx ON queue_windows (requester_id, starts_at DESC);
CREATE INDEX queue_windows_requested_idx ON queue_windows (created_at) WHERE state = 'requested';
