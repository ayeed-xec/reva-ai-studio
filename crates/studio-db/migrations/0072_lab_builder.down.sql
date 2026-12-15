DROP TRIGGER IF EXISTS labs_experiments_of_published_versions_are_immutable ON labs_experiments;
DROP FUNCTION IF EXISTS labs_refuse_published_experiment_change();
DROP TABLE IF EXISTS labs_version_changes;
DROP TABLE IF EXISTS labs_experiment_drafts;
ALTER TABLE labs_trials DROP COLUMN IF EXISTS experiment_results;
ALTER TABLE labs_versions DROP COLUMN IF EXISTS untested_acknowledged_by;
