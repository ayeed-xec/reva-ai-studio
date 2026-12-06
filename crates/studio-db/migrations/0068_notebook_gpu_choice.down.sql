DROP TABLE notebooks_gpu_sessions;

ALTER TABLE labs_versions DROP CONSTRAINT labs_versions_memory_check;
ALTER TABLE labs_trials DROP CONSTRAINT labs_trials_memory_check;

ALTER TABLE labs_versions DISABLE TRIGGER labs_versions_published_are_immutable;
UPDATE labs_versions SET runtime = 'server' WHERE runtime::text = 'either';
ALTER TABLE labs_versions ENABLE TRIGGER labs_versions_published_are_immutable;
UPDATE labs_trials SET runtime = 'server' WHERE runtime::text = 'either';

ALTER TYPE labs_runtime RENAME TO labs_runtime_with_either;
CREATE TYPE labs_runtime AS ENUM ('browser', 'server');
ALTER TABLE labs_versions ALTER COLUMN runtime TYPE labs_runtime USING runtime::text::labs_runtime;
ALTER TABLE labs_trials ALTER COLUMN runtime TYPE labs_runtime USING runtime::text::labs_runtime;
DROP TYPE labs_runtime_with_either;

ALTER TABLE labs_versions ADD CONSTRAINT labs_versions_check
    CHECK ((runtime = 'server') = (memory_mb IS NOT NULL));
ALTER TABLE labs_trials ADD CONSTRAINT labs_trials_check3
    CHECK ((runtime = 'server') = (memory_mb IS NOT NULL));
