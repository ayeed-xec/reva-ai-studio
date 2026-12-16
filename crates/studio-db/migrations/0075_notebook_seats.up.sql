CREATE TABLE notebooks_lab_notebooks (
    id uuid PRIMARY KEY,
    user_id uuid NOT NULL REFERENCES users (id),
    lab_id uuid NOT NULL,
    lab_version integer NOT NULL,
    assignment_id uuid REFERENCES labs_assignments (id),
    due_at timestamptz,
    created_at timestamptz NOT NULL,
    UNIQUE (user_id, lab_id)
);

CREATE TABLE notebooks_sections (
    notebook_id uuid NOT NULL REFERENCES notebooks_lab_notebooks (id) ON DELETE CASCADE,
    experiment_id uuid NOT NULL REFERENCES labs_experiments (id) ON DELETE CASCADE,
    position integer NOT NULL CHECK (position >= 0),
    heading text NOT NULL CHECK (heading <> ''),
    gpu boolean NOT NULL,
    PRIMARY KEY (notebook_id, experiment_id)
);

CREATE INDEX notebooks_sections_experiment_idx ON notebooks_sections (experiment_id);

CREATE TABLE planner_seat_presence (
    turn_id uuid PRIMARY KEY REFERENCES planner_turns (id) ON DELETE CASCADE,
    joined_at timestamptz NOT NULL,
    last_seen_at timestamptz NOT NULL,
    CHECK (last_seen_at >= joined_at)
);

CREATE TABLE planner_seat_waiting (
    reservation_id uuid NOT NULL REFERENCES planner_reservations (id) ON DELETE CASCADE,
    user_id uuid NOT NULL REFERENCES users (id),
    since timestamptz NOT NULL,
    PRIMARY KEY (reservation_id, user_id)
);

INSERT INTO role_permissions (role_id, permission)
SELECT roles.id, 'people.request_batch'
FROM roles
WHERE roles.key = 'student'
ON CONFLICT DO NOTHING;
