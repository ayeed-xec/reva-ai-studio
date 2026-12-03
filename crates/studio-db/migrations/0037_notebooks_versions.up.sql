CREATE TYPE notebooks_version_kind AS ENUM ('manual', 'submitted', 'session_ended', 'before_restore');

CREATE TABLE notebooks_versions (
    id uuid PRIMARY KEY,
    lab_id uuid NOT NULL,
    student_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    kind notebooks_version_kind NOT NULL,
    note text NOT NULL DEFAULT '' CHECK (char_length(note) <= 200),
    file_name text NOT NULL CHECK (file_name <> ''),
    blob_key text NOT NULL UNIQUE,
    bytes integer NOT NULL CHECK (bytes > 0 AND bytes <= 20971520),
    digest text NOT NULL CHECK (char_length(digest) = 64),
    created_at timestamptz NOT NULL
);

CREATE INDEX notebooks_versions_student_lab_idx ON notebooks_versions (student_id, lab_id, created_at DESC);

INSERT INTO role_permissions (role_id, permission)
SELECT roles.id, 'notebooks.view_student_versions'
FROM roles
WHERE roles.key = 'batch_teacher'
ON CONFLICT DO NOTHING;
