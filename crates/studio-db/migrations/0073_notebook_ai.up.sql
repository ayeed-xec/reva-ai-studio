CREATE TABLE chat_notebook_ai_cells (
    student_id uuid NOT NULL REFERENCES users (id),
    experiment_id uuid NOT NULL REFERENCES labs_experiments (id) ON DELETE CASCADE,
    ai_written integer NOT NULL CHECK (ai_written >= 0),
    total integer NOT NULL CHECK (total >= ai_written),
    suggested integer NOT NULL DEFAULT 0 CHECK (suggested >= 0),
    accepted integer NOT NULL DEFAULT 0 CHECK (accepted >= 0 AND accepted <= suggested),
    updated_at timestamptz NOT NULL,
    PRIMARY KEY (student_id, experiment_id)
);

CREATE INDEX chat_notebook_ai_cells_experiment_idx ON chat_notebook_ai_cells (experiment_id);

CREATE TABLE chat_notebook_ai_answers (
    id uuid PRIMARY KEY,
    student_id uuid NOT NULL REFERENCES users (id),
    experiment_id uuid NOT NULL REFERENCES labs_experiments (id) ON DELETE CASCADE,
    question text NOT NULL CHECK (question <> '' AND length(question) <= 500),
    answer text NOT NULL CHECK (length(answer) <= 4000),
    created_at timestamptz NOT NULL
);

CREATE INDEX chat_notebook_ai_answers_student_idx ON chat_notebook_ai_answers (student_id, experiment_id, created_at);
