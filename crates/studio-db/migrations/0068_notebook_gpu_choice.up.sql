ALTER TYPE labs_runtime ADD VALUE IF NOT EXISTS 'either';

DO $$
DECLARE
    found record;
BEGIN
    FOR found IN
        SELECT conrelid::regclass AS owner, conname
        FROM pg_constraint
        WHERE conrelid IN ('labs_versions'::regclass, 'labs_trials'::regclass)
          AND contype = 'c'
          AND pg_get_constraintdef(oid) LIKE '%runtime = ''server''%'
    LOOP
        EXECUTE format('ALTER TABLE %s DROP CONSTRAINT %I', found.owner, found.conname);
    END LOOP;
END;
$$;

ALTER TABLE labs_versions ADD CONSTRAINT labs_versions_memory_check
    CHECK ((runtime <> 'browser') = (memory_mb IS NOT NULL));
ALTER TABLE labs_trials ADD CONSTRAINT labs_trials_memory_check
    CHECK ((runtime <> 'browser') = (memory_mb IS NOT NULL));

CREATE TABLE notebooks_gpu_sessions (
    id uuid PRIMARY KEY,
    user_id uuid NOT NULL,
    lab_id uuid NOT NULL,
    started_at timestamptz NOT NULL,
    stopped_at timestamptz,
    CHECK (stopped_at IS NULL OR stopped_at >= started_at)
);

CREATE INDEX notebooks_gpu_sessions_user_idx ON notebooks_gpu_sessions (user_id, started_at);
CREATE UNIQUE INDEX notebooks_gpu_sessions_open_idx ON notebooks_gpu_sessions (user_id) WHERE stopped_at IS NULL;
