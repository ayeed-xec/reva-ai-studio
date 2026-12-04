CREATE TABLE datasets_syncs (
    target text NOT NULL CHECK (target IN ('cluster', 'aidaptiv')),
    path text NOT NULL CHECK (path ~ '^[a-z0-9][a-z0-9-]*(/[a-z0-9][a-z0-9-]*)*$'),
    dataset_id uuid NOT NULL,
    version integer NOT NULL CHECK (version > 0),
    folder text NOT NULL CHECK (folder <> ''),
    bytes bigint NOT NULL CHECK (bytes >= 0),
    files integer NOT NULL CHECK (files >= 0),
    want text NOT NULL CHECK (want IN ('copy', 'remove')),
    state text NOT NULL CHECK (state IN ('pending', 'running', 'done', 'failed')),
    running text CHECK (running IN ('copy', 'remove')),
    workload text,
    token_hash text,
    attempts integer NOT NULL CHECK (attempts >= 0),
    error text,
    next_at timestamptz NOT NULL,
    started_at timestamptz,
    updated_at timestamptz NOT NULL,
    PRIMARY KEY (target, path),
    CONSTRAINT datasets_syncs_running_complete CHECK (
        (state = 'running') = (running IS NOT NULL AND workload IS NOT NULL AND started_at IS NOT NULL)
    ),
    CONSTRAINT datasets_syncs_token_only_while_copying CHECK (token_hash IS NULL OR running = 'copy')
);

CREATE INDEX datasets_syncs_dataset_idx ON datasets_syncs (dataset_id);
CREATE INDEX datasets_syncs_due_idx ON datasets_syncs (next_at) WHERE state IN ('pending', 'failed');
CREATE UNIQUE INDEX datasets_syncs_workload_idx ON datasets_syncs (workload) WHERE workload IS NOT NULL;
CREATE UNIQUE INDEX datasets_syncs_token_idx ON datasets_syncs (token_hash) WHERE token_hash IS NOT NULL;

CREATE TABLE datasets_in_aidaptiv (
    person_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    dataset_id uuid NOT NULL REFERENCES datasets_entries (id) ON DELETE CASCADE,
    added_at timestamptz NOT NULL,
    PRIMARY KEY (person_id, dataset_id)
);

CREATE INDEX datasets_in_aidaptiv_dataset_idx ON datasets_in_aidaptiv (dataset_id);

INSERT INTO jobs (id, kind, idempotency_key, payload, max_attempts, run_at, created_at, updated_at)
VALUES (gen_random_uuid(), 'datasets.sync', 'migration-0042', '{"everything": true}'::jsonb, 5, now(), now(), now())
ON CONFLICT (kind, idempotency_key) DO NOTHING;
