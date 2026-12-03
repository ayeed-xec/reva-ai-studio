CREATE TABLE people_compute_requests (
    id uuid PRIMARY KEY,
    student_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    requested_minutes integer NOT NULL CHECK (requested_minutes > 0),
    slice_gb smallint NOT NULL CHECK (slice_gb > 0),
    reason text NOT NULL CHECK (reason <> ''),
    status text NOT NULL CHECK (status IN ('pending', 'endorsed', 'approved', 'declined')),
    endorsed_by uuid REFERENCES users (id) ON DELETE SET NULL,
    endorsed_at timestamptz,
    decided_by uuid REFERENCES users (id) ON DELETE SET NULL,
    decided_at timestamptz,
    granted_minutes integer CHECK (granted_minutes > 0),
    expires_at timestamptz,
    decision_note text,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    CONSTRAINT people_compute_requests_grant_complete CHECK (
        status <> 'approved' OR (granted_minutes IS NOT NULL AND expires_at IS NOT NULL)
    )
);

CREATE INDEX people_compute_requests_student_idx ON people_compute_requests (student_id, created_at);
CREATE INDEX people_compute_requests_status_idx ON people_compute_requests (status, created_at);
CREATE UNIQUE INDEX people_compute_requests_one_open_idx
    ON people_compute_requests (student_id) WHERE status IN ('pending', 'endorsed');

CREATE TABLE people_compute_charges (
    booking_id uuid PRIMARY KEY,
    student_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    minutes integer NOT NULL CHECK (minutes >= 0),
    created_at timestamptz NOT NULL
);

CREATE INDEX people_compute_charges_student_idx ON people_compute_charges (student_id);

INSERT INTO notifications_templates (id, topic, subject, body, created_at, updated_at)
VALUES
    (gen_random_uuid(), 'people.request_decided', 'Your request for GPU hours: {{decision}}',
     'Your request for GPU hours was {{decision}} on {{time}}. {{detail}}', now(), now())
ON CONFLICT (topic) DO NOTHING;
