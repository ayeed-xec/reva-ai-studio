DELETE FROM role_permissions
WHERE permission = 'finetune.open_lab_window'
   OR (permission = 'finetune.run' AND role_id IN (SELECT id FROM roles WHERE key IN ('student', 'faculty')));

INSERT INTO role_permissions (role_id, permission)
SELECT id, 'booking.book_student_slice' FROM roles WHERE key IN ('student', 'faculty')
ON CONFLICT DO NOTHING;

DROP TABLE finetune_lab_windows;
DROP TABLE finetune_datasets;

DELETE FROM finetune_runs WHERE booking_id IS NULL;

DROP INDEX finetune_runs_class_admitted_at_idx;
DROP INDEX finetune_runs_one_active_class_run_idx;
DROP INDEX finetune_runs_one_live_per_booking_idx;

ALTER TABLE finetune_runs
    DROP CONSTRAINT finetune_runs_check,
    DROP CONSTRAINT finetune_runs_booked_or_class_check,
    DROP CONSTRAINT finetune_runs_spec_once_started_check,
    DROP CONSTRAINT finetune_runs_slice_while_admitted_check,
    DROP COLUMN reserved_mib,
    DROP COLUMN micro_batch,
    DROP COLUMN seq_len,
    DROP COLUMN class_slice,
    DROP COLUMN admitted_at,
    DROP COLUMN time_limit_minutes,
    DROP COLUMN report,
    ALTER COLUMN booking_id SET NOT NULL,
    ALTER COLUMN job_spec SET NOT NULL;

ALTER TYPE finetune_run_state RENAME TO finetune_run_state_with_classes;
CREATE TYPE finetune_run_state AS ENUM ('starting', 'running', 'succeeded', 'failed', 'stopped');
ALTER TABLE finetune_runs
    ALTER COLUMN state TYPE finetune_run_state USING state::text::finetune_run_state;
DROP TYPE finetune_run_state_with_classes;

ALTER TABLE finetune_runs
    ADD CONSTRAINT finetune_runs_check CHECK ((state IN ('succeeded', 'failed', 'stopped')) = (finished_at IS NOT NULL));
CREATE UNIQUE INDEX finetune_runs_one_live_per_booking_idx ON finetune_runs (booking_id)
    WHERE state IN ('starting', 'running');
