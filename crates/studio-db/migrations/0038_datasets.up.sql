CREATE TABLE datasets_entries (
    id uuid PRIMARY KEY,
    slug text NOT NULL UNIQUE CHECK (slug ~ '^[a-z0-9][a-z0-9-]{0,62}$'),
    owner_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    kind text NOT NULL CHECK (kind IN ('reva', 'private', 'shared')),
    name text NOT NULL CHECK (name <> ''),
    description text NOT NULL,
    source text NOT NULL,
    licence text CHECK (licence <> ''),
    personal_data boolean NOT NULL,
    hidden_at timestamptz,
    hidden_by uuid REFERENCES users (id) ON DELETE SET NULL,
    hidden_reason text,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    CONSTRAINT datasets_entries_personal_data_stays_private CHECK (NOT personal_data OR kind = 'private'),
    CONSTRAINT datasets_entries_shared_has_licence CHECK (kind = 'private' OR licence IS NOT NULL),
    CONSTRAINT datasets_entries_hidden_complete CHECK ((hidden_at IS NULL) = (hidden_reason IS NULL))
);

CREATE INDEX datasets_entries_owner_idx ON datasets_entries (owner_id);
CREATE INDEX datasets_entries_kind_idx ON datasets_entries (kind) WHERE kind <> 'private';

CREATE TABLE datasets_versions (
    dataset_id uuid NOT NULL REFERENCES datasets_entries (id) ON DELETE CASCADE,
    version integer NOT NULL CHECK (version > 0),
    folder text NOT NULL CHECK (folder <> ''),
    bytes bigint NOT NULL CHECK (bytes >= 0),
    files integer NOT NULL CHECK (files > 0),
    format text NOT NULL,
    origin text NOT NULL CHECK (origin IN ('upload', 'onedrive')),
    added_by uuid REFERENCES users (id) ON DELETE SET NULL,
    created_at timestamptz NOT NULL,
    PRIMARY KEY (dataset_id, version)
);

CREATE TABLE datasets_batches (
    dataset_id uuid NOT NULL REFERENCES datasets_entries (id) ON DELETE CASCADE,
    batch_id uuid NOT NULL,
    PRIMARY KEY (dataset_id, batch_id)
);

CREATE INDEX datasets_batches_batch_idx ON datasets_batches (batch_id);

CREATE TABLE datasets_in_notebooks (
    owner_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    dataset_id uuid NOT NULL REFERENCES datasets_entries (id) ON DELETE CASCADE,
    added_at timestamptz NOT NULL,
    PRIMARY KEY (owner_id, dataset_id)
);

CREATE TABLE datasets_audit (
    id uuid PRIMARY KEY,
    dataset_id uuid NOT NULL REFERENCES datasets_entries (id) ON DELETE CASCADE,
    actor_id uuid REFERENCES users (id) ON DELETE SET NULL,
    action text NOT NULL CHECK (action IN ('hidden', 'shown')),
    reason text NOT NULL CHECK (reason <> ''),
    at timestamptz NOT NULL
);

CREATE INDEX datasets_audit_dataset_idx ON datasets_audit (dataset_id, at);

CREATE TABLE datasets_uploads (
    id uuid PRIMARY KEY,
    owner_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    bytes bigint NOT NULL CHECK (bytes >= 0),
    files integer NOT NULL CHECK (files >= 0),
    origin text NOT NULL CHECK (origin IN ('upload', 'onedrive')),
    created_at timestamptz NOT NULL
);

CREATE INDEX datasets_uploads_owner_idx ON datasets_uploads (owner_id);

CREATE TABLE datasets_people (
    owner_id uuid PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    base_gib integer NOT NULL CHECK (base_gib > 0),
    seen_at timestamptz NOT NULL
);

CREATE TABLE datasets_storage_requests (
    id uuid PRIMARY KEY,
    owner_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    requested_gib integer NOT NULL CHECK (requested_gib > 0),
    reason text NOT NULL CHECK (reason <> ''),
    status text NOT NULL CHECK (status IN ('pending', 'approved', 'declined')),
    granted_gib integer CHECK (granted_gib > 0),
    decided_by uuid REFERENCES users (id) ON DELETE SET NULL,
    decided_at timestamptz,
    decision_note text,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    CONSTRAINT datasets_storage_requests_grant_complete CHECK ((status = 'approved') = (granted_gib IS NOT NULL))
);

CREATE UNIQUE INDEX datasets_storage_requests_one_open_idx
    ON datasets_storage_requests (owner_id) WHERE status = 'pending';

CREATE TABLE datasets_onedrive_links (
    owner_id uuid PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    drive_owner text NOT NULL,
    connected_at timestamptz NOT NULL
);

CREATE TABLE datasets_onedrive_pending (
    state text PRIMARY KEY CHECK (state <> ''),
    owner_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    verifier text NOT NULL CHECK (verifier <> ''),
    created_at timestamptz NOT NULL
);

CREATE TABLE datasets_onedrive_imports (
    id uuid PRIMARY KEY,
    owner_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    item_id text NOT NULL CHECK (item_id <> ''),
    item_name text NOT NULL,
    dataset_id uuid REFERENCES datasets_entries (id) ON DELETE SET NULL,
    status text NOT NULL CHECK (status IN ('waiting', 'copying', 'done', 'failed')),
    message text,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL
);

CREATE INDEX datasets_onedrive_imports_owner_idx ON datasets_onedrive_imports (owner_id, created_at);

ALTER TABLE queue_jobs ADD COLUMN datasets text[] NOT NULL DEFAULT '{}';

INSERT INTO role_permissions (role_id, permission)
SELECT roles.id, granted.permission
FROM (VALUES
    ('student', 'datasets.use'),
    ('researcher', 'datasets.use'),
    ('researcher', 'datasets.store_more'),
    ('faculty', 'datasets.use'),
    ('faculty', 'datasets.store_more'),
    ('faculty', 'datasets.publish'),
    ('admin', 'datasets.use'),
    ('admin', 'datasets.store_more'),
    ('admin', 'datasets.publish'),
    ('admin', 'datasets.oversee')
) AS granted (key, permission)
JOIN roles ON roles.key = granted.key
ON CONFLICT DO NOTHING;
