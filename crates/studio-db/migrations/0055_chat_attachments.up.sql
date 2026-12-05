CREATE TABLE chat_attachments (
    id uuid PRIMARY KEY,
    user_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name text NOT NULL CHECK (name <> '' AND char_length(name) <= 120),
    kind text NOT NULL CHECK (kind IN ('pdf', 'png', 'jpeg', 'webp', 'xlsx', 'pptx', 'csv')),
    size_bytes bigint NOT NULL CHECK (size_bytes > 0),
    blob_key text NOT NULL UNIQUE,
    created_at timestamptz NOT NULL
);

CREATE INDEX chat_attachments_user_id_idx ON chat_attachments (user_id);
CREATE INDEX chat_attachments_created_at_idx ON chat_attachments (created_at);
