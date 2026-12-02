CREATE TYPE finetune_template AS ENUM ('lora', 'qlora');
CREATE TYPE finetune_run_state AS ENUM ('starting', 'running', 'succeeded', 'failed', 'stopped');
CREATE TYPE finetune_metric AS ENUM ('gpu_memory_used_bytes', 'gpu_utilisation_percent');
CREATE TYPE finetune_artefact_kind AS ENUM ('adapter', 'checkpoints');

CREATE TABLE finetune_runs (
    id uuid PRIMARY KEY,
    owner_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    booking_id uuid NOT NULL,
    name text NOT NULL CHECK (name <> ''),
    template finetune_template NOT NULL,
    base_model text NOT NULL CHECK (base_model <> ''),
    dataset text NOT NULL CHECK (dataset <> ''),
    lora_rank integer NOT NULL CHECK (lora_rank > 0),
    epochs integer NOT NULL CHECK (epochs > 0),
    namespace text NOT NULL CHECK (namespace <> ''),
    job_spec jsonb NOT NULL,
    state finetune_run_state NOT NULL,
    outcome text,
    started_at timestamptz NOT NULL,
    finished_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CHECK ((state IN ('succeeded', 'failed', 'stopped')) = (finished_at IS NOT NULL))
);

CREATE INDEX finetune_runs_owner_id_started_at_idx ON finetune_runs (owner_id, started_at DESC);
CREATE UNIQUE INDEX finetune_runs_one_live_per_booking_idx ON finetune_runs (booking_id)
    WHERE state IN ('starting', 'running');

CREATE TABLE finetune_run_metrics (
    id uuid PRIMARY KEY,
    run_id uuid NOT NULL REFERENCES finetune_runs (id) ON DELETE CASCADE,
    metric finetune_metric NOT NULL,
    value double precision NOT NULL,
    recorded_at timestamptz NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (run_id, metric, recorded_at)
);

CREATE TABLE finetune_run_artefacts (
    id uuid PRIMARY KEY,
    run_id uuid NOT NULL REFERENCES finetune_runs (id) ON DELETE CASCADE,
    kind finetune_artefact_kind NOT NULL,
    location text NOT NULL CHECK (location <> ''),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    UNIQUE (run_id, kind)
);
