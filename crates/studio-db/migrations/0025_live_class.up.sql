CREATE TABLE gateway_class_answer_lengths (
    class_session_id uuid PRIMARY KEY,
    completion_tokens integer NOT NULL CHECK (completion_tokens BETWEEN 1 AND 8192),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);
