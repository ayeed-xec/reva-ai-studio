CREATE TYPE labs_trial_outcome AS ENUM ('checked', 'timed_out', 'stopped');

CREATE TABLE labs_trials (
    id uuid PRIMARY KEY,
    library_id text REFERENCES labs_library_labs (id) ON DELETE CASCADE,
    library_version integer,
    lab_id uuid REFERENCES labs_labs (id) ON DELETE CASCADE,
    lab_version integer,
    slug text NOT NULL,
    title text NOT NULL,
    runtime labs_runtime NOT NULL,
    memory_mb integer CHECK (memory_mb > 0),
    solution_key text,
    checks_key text,
    run_by uuid NOT NULL,
    started_at timestamptz NOT NULL,
    outcome labs_trial_outcome,
    checks jsonb NOT NULL DEFAULT '[]',
    reason text,
    output jsonb NOT NULL DEFAULT '[]',
    finished_at timestamptz,
    CHECK ((library_id IS NULL) = (library_version IS NULL)),
    CHECK ((lab_id IS NULL) = (lab_version IS NULL)),
    CHECK ((library_id IS NULL) <> (lab_id IS NULL)),
    CHECK ((runtime = 'server') = (memory_mb IS NOT NULL)),
    CHECK ((outcome IS NULL) = (finished_at IS NULL))
);

CREATE INDEX labs_trials_library_id_idx ON labs_trials (library_id, started_at);
CREATE INDEX labs_trials_lab_id_idx ON labs_trials (lab_id, started_at);
