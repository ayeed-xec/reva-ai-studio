DROP TABLE audit_details;

DROP TABLE planner_attendance_runs;

ALTER TABLE planner_attendance
    DROP COLUMN finalised_at,
    DROP COLUMN auto_joined;
