CREATE TYPE clusterops_serving_change AS ENUM ('switch_model', 'change_settings', 'add_engine', 'remove_engine');

CREATE TABLE clusterops_serving_changes (
    id uuid PRIMARY KEY,
    kind clusterops_serving_change NOT NULL,
    tier text NOT NULL CHECK (tier <> ''),
    engine text NOT NULL CHECK (engine <> ''),
    wanted jsonb NOT NULL,
    previous jsonb NOT NULL,
    reason text NOT NULL CHECK (char_length(reason) BETWEEN 1 AND 500),
    steps_done smallint NOT NULL DEFAULT 0 CHECK (steps_done >= 0),
    step_count smallint NOT NULL CHECK (step_count > 0),
    stopped text,
    rolled_back boolean NOT NULL DEFAULT false,
    started_by uuid NOT NULL REFERENCES users (id),
    updated_by uuid NOT NULL REFERENCES users (id),
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    CHECK (steps_done <= step_count)
);

CREATE UNIQUE INDEX clusterops_serving_changes_one_open_per_tier
    ON clusterops_serving_changes (tier)
    WHERE steps_done < step_count;

CREATE INDEX clusterops_serving_changes_newest
    ON clusterops_serving_changes (created_at DESC, id DESC);
