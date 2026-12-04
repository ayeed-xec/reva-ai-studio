DELETE FROM role_permissions WHERE permission = 'finetune.inspect_jobs';
DELETE FROM finetune_runs WHERE engine = 'aidaptiv';

DROP INDEX finetune_runs_one_run_per_offload_slot_idx;
DROP INDEX finetune_runs_one_active_class_run_idx;
CREATE UNIQUE INDEX finetune_runs_one_active_class_run_idx ON finetune_runs (owner_id)
    WHERE booking_id IS NULL AND state IN ('waiting', 'starting', 'running');

ALTER TABLE finetune_runs
    DROP CONSTRAINT finetune_runs_aidaptiv_check,
    DROP CONSTRAINT finetune_runs_booked_or_class_check,
    DROP CONSTRAINT finetune_runs_spec_once_started_check,
    DROP COLUMN offload_claim,
    DROP COLUMN engine,
    ADD CONSTRAINT finetune_runs_booked_or_class_check CHECK ((booking_id IS NULL) = (reserved_mib IS NOT NULL)),
    ADD CONSTRAINT finetune_runs_spec_once_started_check CHECK ((job_spec IS NULL) = (admitted_at IS NULL AND booking_id IS NULL));

DROP TYPE finetune_engine;
