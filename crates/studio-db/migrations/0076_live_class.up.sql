CREATE TABLE planner_lab_presence (
    reservation_id uuid NOT NULL REFERENCES planner_reservations (id) ON DELETE CASCADE,
    user_id uuid NOT NULL REFERENCES users (id),
    joined_at timestamptz NOT NULL,
    last_seen_at timestamptz NOT NULL,
    seen_seconds integer NOT NULL DEFAULT 0 CHECK (seen_seconds >= 0),
    PRIMARY KEY (reservation_id, user_id),
    CHECK (last_seen_at >= joined_at)
);

CREATE TABLE planner_live_messages (
    id uuid PRIMARY KEY,
    reservation_id uuid NOT NULL REFERENCES planner_reservations (id) ON DELETE CASCADE,
    student_id uuid NOT NULL REFERENCES users (id),
    sender_id uuid NOT NULL REFERENCES users (id),
    body text NOT NULL CHECK (btrim(body) <> '' AND char_length(body) <= 2000),
    sent_at timestamptz NOT NULL
);

CREATE INDEX planner_live_messages_student_idx ON planner_live_messages (student_id, sent_at DESC);
CREATE INDEX planner_live_messages_reservation_idx ON planner_live_messages (reservation_id, sent_at);

CREATE TABLE planner_live_actions (
    id uuid PRIMARY KEY,
    reservation_id uuid NOT NULL REFERENCES planner_reservations (id) ON DELETE CASCADE,
    actor_id uuid NOT NULL REFERENCES users (id),
    kind text NOT NULL CHECK (kind IN ('message', 'swap', 'spare_minutes', 'extend', 'attendance_confirmed')),
    detail jsonb NOT NULL DEFAULT '{}',
    at timestamptz NOT NULL
);

CREATE INDEX planner_live_actions_reservation_idx ON planner_live_actions (reservation_id, at);

CREATE TABLE planner_attendance (
    reservation_id uuid NOT NULL REFERENCES planner_reservations (id) ON DELETE CASCADE,
    user_id uuid NOT NULL REFERENCES users (id),
    auto_present boolean NOT NULL,
    auto_completed boolean NOT NULL,
    present boolean NOT NULL,
    completed boolean NOT NULL,
    joined_at timestamptz,
    cpu_minutes integer NOT NULL DEFAULT 0 CHECK (cpu_minutes >= 0),
    gpu_minutes integer NOT NULL DEFAULT 0 CHECK (gpu_minutes >= 0),
    checks_run integer NOT NULL DEFAULT 0 CHECK (checks_run >= 0),
    submitted boolean NOT NULL DEFAULT false,
    note text NOT NULL DEFAULT '' CHECK (char_length(note) <= 500),
    corrected_by uuid REFERENCES users (id),
    confirmed_by uuid REFERENCES users (id),
    confirmed_at timestamptz,
    updated_at timestamptz NOT NULL,
    PRIMARY KEY (reservation_id, user_id),
    CHECK ((confirmed_at IS NULL) = (confirmed_by IS NULL))
);

CREATE INDEX planner_attendance_user_idx ON planner_attendance (user_id);

INSERT INTO notifications_templates (id, topic, subject, body, created_at, updated_at)
VALUES (gen_random_uuid(), 'decisions.mentor_message', 'Message from your mentor: {{what}}', E'{{detail}}', now(), now())
ON CONFLICT (topic) DO NOTHING;
