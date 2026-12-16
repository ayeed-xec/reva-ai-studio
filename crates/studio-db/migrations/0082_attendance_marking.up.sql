ALTER TABLE planner_attendance
    ADD COLUMN auto_joined boolean NOT NULL DEFAULT false,
    ADD COLUMN finalised_at timestamptz;

CREATE TABLE planner_attendance_runs (
    reservation_id uuid PRIMARY KEY REFERENCES planner_reservations (id) ON DELETE CASCADE,
    marked_at timestamptz NOT NULL,
    finalised_at timestamptz
);

CREATE TABLE audit_details (
    audit_id uuid PRIMARY KEY REFERENCES audit_events (id) ON DELETE CASCADE,
    target_user uuid,
    detail text NOT NULL CHECK (char_length(detail) <= 2000)
);
