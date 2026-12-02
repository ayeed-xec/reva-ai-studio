CREATE TYPE labs_rung AS ENUM ('cpu_only', 'class_model', 'frozen_model', 'training_slice');
CREATE TYPE labs_runtime AS ENUM ('browser', 'server');
CREATE TYPE labs_capacity AS ENUM ('ready', 'reserved');

CREATE TABLE labs_labs (
    id uuid PRIMARY KEY,
    slug text NOT NULL UNIQUE CHECK (slug ~ '^[A-Za-z0-9][A-Za-z0-9-]{0,39}$'),
    title text NOT NULL CHECK (title <> ''),
    summary text NOT NULL,
    owner_id uuid NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX labs_labs_owner_id_idx ON labs_labs (owner_id);

CREATE TABLE labs_versions (
    lab_id uuid NOT NULL REFERENCES labs_labs (id),
    number integer NOT NULL CHECK (number > 0),
    rung labs_rung NOT NULL,
    runtime labs_runtime NOT NULL,
    memory_mb integer CHECK (memory_mb > 0),
    input_tokens integer NOT NULL CHECK (input_tokens > 0),
    output_tokens integer NOT NULL CHECK (output_tokens > 0),
    published_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (lab_id, number),
    CHECK ((runtime = 'server') = (memory_mb IS NOT NULL))
);

CREATE FUNCTION labs_refuse_published_version_change() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    RAISE EXCEPTION 'version % of lab % is published and cannot change', OLD.number, OLD.lab_id
        USING ERRCODE = 'integrity_constraint_violation';
END;
$$;

CREATE TRIGGER labs_versions_published_are_immutable
    BEFORE UPDATE OR DELETE ON labs_versions
    FOR EACH ROW
    WHEN (OLD.published_at IS NOT NULL)
    EXECUTE FUNCTION labs_refuse_published_version_change();

CREATE TABLE labs_class_slots (
    id uuid PRIMARY KEY,
    cohort_id uuid NOT NULL,
    name text NOT NULL CHECK (name <> ''),
    starts_at timestamptz NOT NULL,
    ends_at timestamptz NOT NULL,
    created_by uuid NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CHECK (ends_at > starts_at)
);

CREATE INDEX labs_class_slots_period_idx ON labs_class_slots USING gist (tstzrange(starts_at, ends_at));

CREATE TABLE labs_assignments (
    id uuid PRIMARY KEY,
    lab_id uuid NOT NULL,
    version integer NOT NULL,
    cohort_id uuid NOT NULL,
    class_slot_id uuid REFERENCES labs_class_slots (id),
    capacity labs_capacity NOT NULL,
    opens_at timestamptz NOT NULL,
    due_at timestamptz NOT NULL,
    published_by uuid NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    FOREIGN KEY (lab_id, version) REFERENCES labs_versions (lab_id, number),
    UNIQUE (lab_id, version, cohort_id),
    CHECK (due_at > opens_at),
    CHECK (capacity = 'ready' OR class_slot_id IS NOT NULL)
);

CREATE INDEX labs_assignments_class_slot_id_idx ON labs_assignments (class_slot_id) WHERE capacity = 'reserved';
CREATE INDEX labs_assignments_opens_at_idx ON labs_assignments (opens_at);
