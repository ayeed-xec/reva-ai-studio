CREATE TYPE people_batch_request_state AS ENUM ('pending', 'added', 'declined');

CREATE TABLE people_batch_requests (
    id uuid PRIMARY KEY,
    user_id uuid NOT NULL,
    note text NOT NULL CHECK (char_length(note) <= 500),
    state people_batch_request_state NOT NULL DEFAULT 'pending',
    created_at timestamptz NOT NULL,
    decided_by uuid,
    decided_at timestamptz,
    CHECK ((state = 'pending') = (decided_at IS NULL))
);

CREATE UNIQUE INDEX people_batch_requests_one_open_idx ON people_batch_requests (user_id) WHERE state = 'pending';
