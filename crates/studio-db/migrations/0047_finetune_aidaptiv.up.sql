CREATE TYPE finetune_engine AS ENUM ('standard', 'aidaptiv');
ALTER TYPE finetune_template ADD VALUE IF NOT EXISTS 'full';
ALTER TYPE finetune_metric ADD VALUE IF NOT EXISTS 'training_loss';
ALTER TYPE finetune_metric ADD VALUE IF NOT EXISTS 'training_step';
ALTER TYPE finetune_artefact_kind ADD VALUE IF NOT EXISTS 'weights';

ALTER TABLE finetune_runs
    DROP CONSTRAINT finetune_runs_booked_or_class_check,
    DROP CONSTRAINT finetune_runs_spec_once_started_check,
    ADD COLUMN engine finetune_engine NOT NULL DEFAULT 'standard',
    ADD COLUMN offload_claim text CHECK (offload_claim <> ''),
    ADD CONSTRAINT finetune_runs_booked_or_class_check
        CHECK (engine = 'aidaptiv' OR (booking_id IS NULL) = (reserved_mib IS NOT NULL)),
    ADD CONSTRAINT finetune_runs_spec_once_started_check
        CHECK (engine = 'aidaptiv' OR (job_spec IS NULL) = (admitted_at IS NULL AND booking_id IS NULL)),
    ADD CONSTRAINT finetune_runs_aidaptiv_check
        CHECK ((engine = 'aidaptiv') = (offload_claim IS NOT NULL)
               AND (engine = 'standard'
                    OR (booking_id IS NULL AND reserved_mib IS NULL AND job_spec IS NOT NULL)));

DROP INDEX finetune_runs_one_active_class_run_idx;
CREATE UNIQUE INDEX finetune_runs_one_active_class_run_idx ON finetune_runs (owner_id)
    WHERE booking_id IS NULL AND engine = 'standard' AND state IN ('waiting', 'starting', 'running');
CREATE UNIQUE INDEX finetune_runs_one_run_per_offload_slot_idx ON finetune_runs (offload_claim)
    WHERE state IN ('starting', 'running');

INSERT INTO role_permissions (role_id, permission)
SELECT roles.id, 'finetune.inspect_jobs' FROM roles WHERE roles.key = 'admin'
ON CONFLICT DO NOTHING;
