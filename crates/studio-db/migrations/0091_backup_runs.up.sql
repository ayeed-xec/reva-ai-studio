CREATE TYPE admin_backup_outcome AS ENUM ('succeeded', 'failed');

CREATE TABLE admin_backup_runs (
    id uuid PRIMARY KEY,
    started_at timestamptz NOT NULL,
    finished_at timestamptz NOT NULL CHECK (finished_at >= started_at),
    outcome admin_backup_outcome NOT NULL,
    archive_name text CHECK (archive_name <> ''),
    size_bytes bigint CHECK (size_bytes >= 0),
    sha256 text CHECK (sha256 ~ '^[0-9a-f]{64}$'),
    table_count integer CHECK (table_count >= 0),
    file_count integer CHECK (file_count >= 0),
    error text CHECK (error <> ''),
    archive_removed_at timestamptz,
    copy_outcome admin_backup_outcome,
    copy_error text CHECK (copy_error <> ''),
    CHECK (
        (outcome = 'succeeded'
            AND num_nonnulls(archive_name, size_bytes, sha256, table_count, file_count) = 5
            AND error IS NULL)
        OR (outcome = 'failed'
            AND num_nonnulls(archive_name, size_bytes, sha256, table_count, file_count,
                             archive_removed_at, copy_outcome) = 0
            AND error IS NOT NULL)
    ),
    CHECK ((copy_error IS NOT NULL) = (copy_outcome IS NOT DISTINCT FROM 'failed'))
);

CREATE INDEX admin_backup_runs_newest ON admin_backup_runs (finished_at DESC, id DESC);

INSERT INTO role_permissions (role_id, permission)
SELECT roles.id, 'admin.view_backups' FROM roles WHERE roles.key = 'admin'
ON CONFLICT DO NOTHING;
