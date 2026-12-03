ALTER TABLE queue_jobs ADD COLUMN admitted_at timestamptz;

UPDATE queue_jobs SET admitted_at = queued_at;

CREATE INDEX queue_jobs_held_idx ON queue_jobs (queued_at, id)
    WHERE state = 'waiting' AND admitted_at IS NULL;
