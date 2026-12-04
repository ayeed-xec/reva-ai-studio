CREATE TYPE labs_library_change AS ENUM ('upload', 'edit', 'restore');

ALTER TABLE labs_library_versions
    ADD COLUMN change labs_library_change NOT NULL DEFAULT 'upload',
    ADD COLUMN created_by uuid,
    ADD COLUMN restored_from integer,
    ALTER COLUMN upload_id DROP NOT NULL;

UPDATE labs_library_versions
SET created_by = labs_library_uploads.uploaded_by
FROM labs_library_uploads
WHERE labs_library_uploads.id = labs_library_versions.upload_id;

ALTER TABLE labs_library_versions
    ALTER COLUMN change DROP DEFAULT,
    ALTER COLUMN created_by SET NOT NULL,
    ADD CONSTRAINT labs_library_versions_change_check CHECK (
        (change = 'upload') = (upload_id IS NOT NULL)
        AND (change = 'restore') = (restored_from IS NOT NULL)
    );

CREATE TABLE labs_library_visibility (
    id uuid PRIMARY KEY,
    library_id text NOT NULL REFERENCES labs_library_labs (id) ON DELETE CASCADE,
    hidden boolean NOT NULL,
    changed_by uuid NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX labs_library_visibility_library_id_idx ON labs_library_visibility (library_id, created_at);
INSERT INTO role_permissions (role_id, permission)
SELECT roles.id, granted.permission
FROM (VALUES
    ('faculty', 'labs.edit_library'),
    ('admin', 'labs.edit_library')
) AS granted (key, permission)
JOIN roles ON roles.key = granted.key
ON CONFLICT DO NOTHING;
