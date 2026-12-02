CREATE TABLE admin_settings (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    student_in_flight_requests integer NOT NULL CHECK (student_in_flight_requests BETWEEN 1 AND 8),
    student_max_input_tokens integer NOT NULL CHECK (student_max_input_tokens BETWEEN 128 AND 8192),
    student_max_output_tokens integer NOT NULL CHECK (student_max_output_tokens BETWEEN 16 AND 4096),
    class_group_size integer NOT NULL CHECK (class_group_size BETWEEN 1 AND 100),
    notebook_cpu_cores integer NOT NULL CHECK (notebook_cpu_cores BETWEEN 1 AND 8),
    notebook_memory_gib integer NOT NULL CHECK (notebook_memory_gib BETWEEN 1 AND 32),
    students_train_on_gpu boolean NOT NULL,
    prompt_retention_days integer NOT NULL CHECK (prompt_retention_days BETWEEN 1 AND 365),
    updated_by uuid NOT NULL,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL
);

CREATE TYPE admin_router_tier AS ENUM ('student', 'researcher');

CREATE TYPE admin_switch_state AS ENUM ('requested', 'completed', 'withdrawn');

CREATE TABLE admin_model_switches (
    id uuid PRIMARY KEY,
    tier admin_router_tier NOT NULL,
    current_model text CHECK (current_model <> ''),
    requested_model text NOT NULL CHECK (requested_model <> ''),
    reason text NOT NULL CHECK (reason <> ''),
    state admin_switch_state NOT NULL,
    requested_by uuid NOT NULL,
    resolved_by uuid,
    resolution_note text CHECK (resolution_note <> ''),
    resolved_at timestamptz,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    CHECK ((state = 'requested') = (resolved_at IS NULL)),
    CHECK ((resolved_by IS NULL) = (resolved_at IS NULL)),
    CHECK ((resolution_note IS NULL) = (resolved_at IS NULL))
);

CREATE UNIQUE INDEX admin_model_switches_one_open_per_tier
    ON admin_model_switches (tier) WHERE state = 'requested';

CREATE INDEX admin_model_switches_created_at ON admin_model_switches (created_at);
