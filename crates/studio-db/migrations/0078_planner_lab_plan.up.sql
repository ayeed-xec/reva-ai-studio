CREATE TABLE planner_lab_plans (
    reservation_id uuid PRIMARY KEY REFERENCES planner_reservations (id) ON DELETE CASCADE,
    students_per_share smallint CHECK (students_per_share IN (1, 2, 4)),
    groups integer CHECK (groups > 0),
    turn_minutes integer CHECK (turn_minutes > 0),
    changeover_minutes integer CHECK (changeover_minutes >= 0),
    seat_cap integer CHECK (seat_cap > 0),
    over_memory boolean NOT NULL DEFAULT false,
    reason text NOT NULL DEFAULT '',
    updated_by uuid NOT NULL REFERENCES users (id),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CHECK (NOT over_memory OR reason <> '')
);

INSERT INTO notifications_templates (id, topic, subject, body, created_at, updated_at)
VALUES (gen_random_uuid(), 'decisions.turn_moved', 'Your GPU turn moved: {{what}}', E'{{detail}}', now(), now())
ON CONFLICT (topic) DO NOTHING;
