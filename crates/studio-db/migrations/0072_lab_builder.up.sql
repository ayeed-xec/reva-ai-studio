ALTER TABLE labs_versions ADD COLUMN untested_acknowledged_by uuid;

ALTER TABLE labs_trials ADD COLUMN experiment_results jsonb NOT NULL DEFAULT '[]'
    CHECK (jsonb_typeof(experiment_results) = 'array');

CREATE TABLE labs_experiment_drafts (
    experiment_id uuid PRIMARY KEY REFERENCES labs_experiments (id) ON DELETE CASCADE,
    solution_key text NOT NULL CHECK (solution_key <> ''),
    checks_key text NOT NULL CHECK (checks_key <> ''),
    drafted_by uuid NOT NULL,
    drafted_at timestamptz NOT NULL
);

CREATE TABLE labs_version_changes (
    lab_id uuid NOT NULL,
    version integer NOT NULL,
    from_version integer NOT NULL,
    changes jsonb NOT NULL CHECK (jsonb_typeof(changes) = 'array'),
    note text NOT NULL DEFAULT '',
    moved_assignments integer NOT NULL CHECK (moved_assignments >= 0),
    created_by uuid NOT NULL,
    created_at timestamptz NOT NULL,
    PRIMARY KEY (lab_id, version),
    FOREIGN KEY (lab_id, version) REFERENCES labs_versions (lab_id, number),
    CHECK (from_version > 0 AND from_version < version)
);

CREATE FUNCTION labs_refuse_published_experiment_change() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    measured text[] := ARRAY['measured_seconds', 'measured_memory_mb', 'measured_at', 'updated_at'];
BEGIN
    IF TG_OP = 'UPDATE' AND (to_jsonb(NEW) - measured) = (to_jsonb(OLD) - measured) THEN
        RETURN NEW;
    END IF;
    IF TG_OP <> 'INSERT' AND EXISTS (
        SELECT 1 FROM labs_versions
        WHERE lab_id = OLD.lab_id AND number = OLD.lab_version AND published_at IS NOT NULL
    ) THEN
        RAISE EXCEPTION 'version % of lab % is published and its experiments cannot change', OLD.lab_version, OLD.lab_id
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    IF TG_OP <> 'DELETE' AND EXISTS (
        SELECT 1 FROM labs_versions
        WHERE lab_id = NEW.lab_id AND number = NEW.lab_version AND published_at IS NOT NULL
    ) THEN
        RAISE EXCEPTION 'version % of lab % is published and its experiments cannot change', NEW.lab_version, NEW.lab_id
            USING ERRCODE = 'integrity_constraint_violation';
    END IF;
    IF TG_OP = 'DELETE' THEN
        RETURN OLD;
    END IF;
    RETURN NEW;
END;
$$;

CREATE TRIGGER labs_experiments_of_published_versions_are_immutable
    BEFORE INSERT OR UPDATE OR DELETE ON labs_experiments
    FOR EACH ROW
    EXECUTE FUNCTION labs_refuse_published_experiment_change();
