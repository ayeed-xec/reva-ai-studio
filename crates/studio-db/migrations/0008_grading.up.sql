CREATE TYPE grading_state AS ENUM ('queued', 'graded', 'timed_out', 'stopped');

CREATE TABLE grading_assignments (
    assignment_id uuid PRIMARY KEY,
    lab_id uuid NOT NULL,
    title text NOT NULL CHECK (btrim(title) <> ''),
    checks_key text NOT NULL,
    time_limit_seconds integer NOT NULL CHECK (time_limit_seconds BETWEEN 10 AND 180),
    points_possible integer NOT NULL CHECK (points_possible > 0),
    released_at timestamptz,
    released_by uuid,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    CHECK ((released_at IS NULL) = (released_by IS NULL))
);

CREATE TABLE grading_submissions (
    id uuid PRIMARY KEY,
    assignment_id uuid NOT NULL REFERENCES grading_assignments (assignment_id),
    student_id uuid NOT NULL,
    notebook_key text NOT NULL,
    state grading_state NOT NULL,
    points_earned integer CHECK (points_earned >= 0),
    points_possible integer CHECK (points_possible > 0),
    executed_key text,
    detail text,
    graded_at timestamptz,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    CHECK ((state = 'queued') = (graded_at IS NULL)),
    CHECK ((graded_at IS NULL) = (points_earned IS NULL)),
    CHECK ((graded_at IS NULL) = (points_possible IS NULL)),
    CHECK (points_earned <= points_possible)
);

CREATE INDEX grading_submissions_latest
    ON grading_submissions (assignment_id, student_id, created_at DESC);

CREATE TABLE grading_checks (
    submission_id uuid NOT NULL REFERENCES grading_submissions (id) ON DELETE CASCADE,
    position integer NOT NULL CHECK (position >= 0),
    name text NOT NULL,
    points integer NOT NULL CHECK (points >= 0),
    passed boolean NOT NULL,
    message text NOT NULL,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    PRIMARY KEY (submission_id, position)
);

CREATE TABLE grading_overrides (
    id uuid PRIMARY KEY,
    submission_id uuid NOT NULL REFERENCES grading_submissions (id) ON DELETE CASCADE,
    reviewer_id uuid NOT NULL,
    points integer NOT NULL CHECK (points >= 0),
    reason text NOT NULL CHECK (btrim(reason) <> ''),
    request_id text NOT NULL,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL
);

CREATE INDEX grading_overrides_submission ON grading_overrides (submission_id, created_at);
