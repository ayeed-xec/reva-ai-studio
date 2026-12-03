DROP INDEX finetune_runs_one_live_per_booking_idx;
ALTER TABLE finetune_runs DROP CONSTRAINT finetune_runs_check;
ALTER TYPE finetune_run_state RENAME TO finetune_run_state_before_classes;
CREATE TYPE finetune_run_state AS ENUM ('waiting', 'starting', 'running', 'succeeded', 'failed', 'stopped');
ALTER TABLE finetune_runs
    ALTER COLUMN state TYPE finetune_run_state USING state::text::finetune_run_state;
DROP TYPE finetune_run_state_before_classes;

ALTER TABLE finetune_runs
    ALTER COLUMN booking_id DROP NOT NULL,
    ALTER COLUMN job_spec DROP NOT NULL,
    ADD COLUMN reserved_mib integer CHECK (reserved_mib > 0),
    ADD COLUMN micro_batch integer CHECK (micro_batch > 0),
    ADD COLUMN seq_len integer CHECK (seq_len > 0),
    ADD COLUMN class_slice smallint CHECK (class_slice >= 0),
    ADD COLUMN admitted_at timestamptz,
    ADD COLUMN time_limit_minutes integer CHECK (time_limit_minutes > 0),
    ADD COLUMN report jsonb,
    ADD CONSTRAINT finetune_runs_check CHECK ((state IN ('succeeded', 'failed', 'stopped')) = (finished_at IS NOT NULL)),
    ADD CONSTRAINT finetune_runs_booked_or_class_check CHECK ((booking_id IS NULL) = (reserved_mib IS NOT NULL)),
    ADD CONSTRAINT finetune_runs_spec_once_started_check CHECK ((job_spec IS NULL) = (admitted_at IS NULL AND booking_id IS NULL)),
    ADD CONSTRAINT finetune_runs_slice_while_admitted_check CHECK ((class_slice IS NULL) = (admitted_at IS NULL));

CREATE UNIQUE INDEX finetune_runs_one_live_per_booking_idx ON finetune_runs (booking_id)
    WHERE state IN ('starting', 'running');
CREATE UNIQUE INDEX finetune_runs_one_active_class_run_idx ON finetune_runs (owner_id)
    WHERE booking_id IS NULL AND state IN ('waiting', 'starting', 'running');
CREATE INDEX finetune_runs_class_admitted_at_idx ON finetune_runs (owner_id, admitted_at)
    WHERE booking_id IS NULL AND admitted_at IS NOT NULL;

CREATE TABLE finetune_datasets (
    id uuid PRIMARY KEY,
    owner_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    name text NOT NULL CHECK (name <> ''),
    content text NOT NULL,
    examples integer NOT NULL CHECK (examples > 0),
    bytes integer NOT NULL CHECK (bytes > 0),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (owner_id, name)
);

CREATE TABLE finetune_lab_windows (
    id uuid PRIMARY KEY,
    batch_id uuid NOT NULL,
    opened_by uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    starts_at timestamptz NOT NULL,
    ends_at timestamptz NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CHECK (ends_at > starts_at)
);

CREATE INDEX finetune_lab_windows_ends_at_idx ON finetune_lab_windows (ends_at);

DELETE FROM role_permissions WHERE permission = 'booking.book_student_slice';

INSERT INTO role_permissions (role_id, permission)
SELECT roles.id, granted.permission
FROM (VALUES
    ('student', 'finetune.run'),
    ('faculty', 'finetune.run'),
    ('faculty', 'finetune.open_lab_window'),
    ('batch_teacher', 'finetune.open_lab_window')
) AS granted (key, permission)
JOIN roles ON roles.key = granted.key
ON CONFLICT DO NOTHING;
