CREATE TYPE clusterops_copy_state AS ENUM ('waiting', 'sending', 'done', 'failed');

CREATE TABLE clusterops_model_uploads (
    id uuid PRIMARY KEY,
    folder text NOT NULL CHECK (folder <> ''),
    files jsonb NOT NULL,
    total_bytes bigint NOT NULL CHECK (total_bytes >= 0),
    created_by uuid NOT NULL REFERENCES users (id),
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL
);

CREATE INDEX clusterops_model_uploads_newest
    ON clusterops_model_uploads (created_at DESC, id DESC);

CREATE TABLE clusterops_model_copies (
    id uuid PRIMARY KEY,
    upload_id uuid NOT NULL REFERENCES clusterops_model_uploads (id) ON DELETE CASCADE,
    server text NOT NULL CHECK (server <> ''),
    job text NOT NULL CHECK (job <> ''),
    ticket text NOT NULL CHECK (char_length(ticket) >= 32),
    sent_bytes bigint NOT NULL DEFAULT 0 CHECK (sent_bytes >= 0),
    state clusterops_copy_state NOT NULL DEFAULT 'waiting',
    note text NOT NULL DEFAULT '',
    rounds integer NOT NULL DEFAULT 0 CHECK (rounds >= 0),
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    UNIQUE (upload_id, server)
);
