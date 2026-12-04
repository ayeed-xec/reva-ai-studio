ALTER TABLE datasets_versions DROP CONSTRAINT datasets_versions_origin_check;
ALTER TABLE datasets_versions ADD CONSTRAINT datasets_versions_origin_check
    CHECK (origin IN ('upload', 'onedrive', 'kaggle'));
ALTER TABLE datasets_uploads DROP CONSTRAINT datasets_uploads_origin_check;
ALTER TABLE datasets_uploads ADD CONSTRAINT datasets_uploads_origin_check
    CHECK (origin IN ('upload', 'onedrive', 'kaggle'));

CREATE TABLE kaggle_accounts (
    owner_id uuid PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    username text NOT NULL CHECK (username <> ''),
    connected_at timestamptz NOT NULL
);

CREATE TABLE kaggle_imports (
    id uuid PRIMARY KEY,
    owner_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    ref text NOT NULL CHECK (ref ~ '^[A-Za-z0-9_.-]+/[A-Za-z0-9_.-]+$'),
    title text NOT NULL,
    licence text,
    bytes bigint NOT NULL CHECK (bytes >= 0),
    in_notebook boolean NOT NULL,
    status text NOT NULL CHECK (status IN ('waiting', 'downloading', 'unpacking', 'done', 'failed')),
    message text,
    received_bytes bigint NOT NULL DEFAULT 0 CHECK (received_bytes >= 0),
    dataset_id uuid REFERENCES datasets_entries (id) ON DELETE SET NULL,
    dataset_slug text,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL
);

CREATE INDEX kaggle_imports_owner_idx ON kaggle_imports (owner_id, created_at);

CREATE TABLE kaggle_runs (
    id uuid PRIMARY KEY,
    owner_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    lab_id uuid NOT NULL,
    lab_title text NOT NULL,
    kernel text NOT NULL CHECK (kernel ~ '^[A-Za-z0-9_.-]+/[a-z0-9-]+$'),
    url text NOT NULL,
    version integer,
    sources text[] NOT NULL DEFAULT '{}',
    gpu boolean NOT NULL,
    internet boolean NOT NULL,
    status text NOT NULL CHECK (status IN ('queued', 'running', 'complete', 'error', 'cancelled')),
    failure text,
    checked_at timestamptz NOT NULL,
    output_status text NOT NULL CHECK (output_status IN ('none', 'waiting', 'pulling', 'pulled', 'failed')),
    output_message text,
    output_files integer NOT NULL DEFAULT 0 CHECK (output_files >= 0),
    output_bytes bigint NOT NULL DEFAULT 0 CHECK (output_bytes >= 0),
    output_folder text,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL
);

CREATE INDEX kaggle_runs_owner_idx ON kaggle_runs (owner_id, lab_id, created_at);

CREATE TABLE kaggle_run_files (
    run_id uuid NOT NULL REFERENCES kaggle_runs (id) ON DELETE CASCADE,
    path text NOT NULL CHECK (path <> ''),
    blob_key text NOT NULL CHECK (blob_key <> ''),
    bytes bigint NOT NULL CHECK (bytes >= 0),
    PRIMARY KEY (run_id, path)
);

INSERT INTO role_permissions (role_id, permission)
SELECT roles.id, granted.permission
FROM (VALUES
    ('student', 'kaggle.use'),
    ('student', 'kaggle.gpu'),
    ('researcher', 'kaggle.use'),
    ('researcher', 'kaggle.gpu'),
    ('faculty', 'kaggle.use'),
    ('faculty', 'kaggle.gpu'),
    ('admin', 'kaggle.use'),
    ('admin', 'kaggle.gpu')
) AS granted (key, permission)
JOIN roles ON roles.key = granted.key
ON CONFLICT DO NOTHING;
