DROP INDEX queue_jobs_held_idx;

UPDATE queue_jobs
SET state = 'stopped',
    outcome = 'Stopped while the queue was being changed. Resume it to continue from its last checkpoint.',
    finished_at = now(),
    updated_at = now()
WHERE state = 'waiting' AND admitted_at IS NULL;

ALTER TABLE queue_jobs DROP COLUMN admitted_at;
