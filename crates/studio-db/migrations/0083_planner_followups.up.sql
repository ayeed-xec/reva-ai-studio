INSERT INTO notifications_templates (id, topic, subject, body, created_at, updated_at)
VALUES (gen_random_uuid(), 'decisions.turn_stranded', 'Your GPU turn lost its GPU: {{what}}', E'{{detail}}', now(), now())
ON CONFLICT (topic) DO NOTHING;

CREATE TABLE planner_attendance_attempts (
    reservation_id uuid PRIMARY KEY REFERENCES planner_reservations (id) ON DELETE CASCADE,
    attempted_at timestamptz NOT NULL,
    failures integer NOT NULL DEFAULT 0 CHECK (failures >= 0)
);
