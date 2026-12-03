CREATE TYPE labs_library_status AS ENUM ('ready', 'planned');
CREATE TYPE labs_library_track AS ENUM ('cpu', 'gpu');

CREATE TABLE labs_library_uploads (
    id uuid PRIMARY KEY,
    file_name text NOT NULL CHECK (file_name <> ''),
    uploaded_by uuid NOT NULL,
    added integer NOT NULL CHECK (added >= 0),
    unchanged integer NOT NULL CHECK (unchanged >= 0),
    created_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX labs_library_uploads_created_at_idx ON labs_library_uploads (created_at DESC);

CREATE TABLE labs_library_labs (
    id text PRIMARY KEY CHECK (id ~ '^[A-Za-z0-9][A-Za-z0-9_-]{0,39}$'),
    hidden boolean NOT NULL DEFAULT false,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE labs_library_versions (
    library_id text NOT NULL REFERENCES labs_library_labs (id) ON DELETE CASCADE,
    version integer NOT NULL CHECK (version > 0),
    status labs_library_status NOT NULL,
    title text NOT NULL CHECK (title <> ''),
    manifest jsonb NOT NULL,
    starter_sha256 text,
    solution_sha256 text,
    checks_sha256 text,
    content_sha256 text NOT NULL,
    upload_id uuid NOT NULL REFERENCES labs_library_uploads (id),
    created_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (library_id, version),
    CHECK ((status = 'ready') = (starter_sha256 IS NOT NULL AND solution_sha256 IS NOT NULL)),
    CHECK (status = 'ready' OR checks_sha256 IS NULL)
);

CREATE INDEX labs_library_versions_upload_id_idx ON labs_library_versions (upload_id);

ALTER TABLE labs_labs
    ADD COLUMN library_id text,
    ADD COLUMN library_version integer,
    ADD CONSTRAINT labs_labs_library_source_check CHECK ((library_id IS NULL) = (library_version IS NULL)),
    ADD CONSTRAINT labs_labs_library_source_fkey FOREIGN KEY (library_id, library_version)
        REFERENCES labs_library_versions (library_id, version);

CREATE INDEX labs_labs_library_id_idx ON labs_labs (library_id) WHERE library_id IS NOT NULL;

INSERT INTO role_permissions (role_id, permission)
SELECT roles.id, granted.permission
FROM (VALUES
    ('faculty', 'labs.browse_library'),
    ('admin', 'labs.browse_library'),
    ('admin', 'labs.manage_library')
) AS granted (key, permission)
JOIN roles ON roles.key = granted.key
ON CONFLICT DO NOTHING;
