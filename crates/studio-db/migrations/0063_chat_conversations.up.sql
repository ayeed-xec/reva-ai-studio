CREATE TABLE chat_conversations (
    id uuid PRIMARY KEY,
    owner_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    title text NOT NULL CHECK (title <> '' AND char_length(title) <= 120),
    model text NOT NULL CHECK (model <> ''),
    turns jsonb NOT NULL CHECK (jsonb_typeof(turns) = 'array'),
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL
);

CREATE INDEX chat_conversations_by_owner ON chat_conversations (owner_id, updated_at DESC);

UPDATE chat_prompts
SET body = body || $blocks$

Every answer to a student must use these blocks:
- Put the concept the question rests on in a ```key-idea block, and any definition in a ```definition block.
- Put a worked example in an ```example block, and a common mistake in a ```warning block when there is one.
- Ask the closing check question as a ```prediction block, never as plain text.$blocks$, updated_at = now()
WHERE name IN ('tutor_relaxed', 'tutor_standard', 'tutor_strict');
