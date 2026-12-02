CREATE TYPE gateway_priority AS ENUM ('live_class', 'graded_work', 'tutor', 'playground');

CREATE TYPE gateway_outcome AS ENUM ('completed', 'cut_short', 'failed', 'cancelled', 'refused');

CREATE TABLE gateway_settings (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    max_in_flight integer NOT NULL CHECK (max_in_flight BETWEEN 1 AND 1024),
    per_user_in_flight integer NOT NULL CHECK (per_user_in_flight BETWEEN 1 AND 16),
    queue_budget_seconds integer NOT NULL CHECK (queue_budget_seconds BETWEEN 1 AND 300),
    live_class_slots integer NOT NULL CHECK (live_class_slots BETWEEN 1 AND max_in_flight),
    graded_work_slots integer NOT NULL CHECK (graded_work_slots BETWEEN 1 AND max_in_flight),
    tutor_slots integer NOT NULL CHECK (tutor_slots BETWEEN 1 AND max_in_flight),
    playground_slots integer NOT NULL CHECK (playground_slots BETWEEN 1 AND max_in_flight),
    lab_prompt_tokens integer NOT NULL CHECK (lab_prompt_tokens > 0),
    lab_completion_tokens integer NOT NULL CHECK (lab_completion_tokens > 0),
    playground_prompt_tokens integer NOT NULL CHECK (playground_prompt_tokens > 0),
    playground_completion_tokens integer NOT NULL CHECK (playground_completion_tokens > 0),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);

INSERT INTO gateway_settings (
    max_in_flight, per_user_in_flight, queue_budget_seconds,
    live_class_slots, graded_work_slots, tutor_slots, playground_slots,
    lab_prompt_tokens, lab_completion_tokens, playground_prompt_tokens, playground_completion_tokens
) VALUES (64, 1, 20, 64, 48, 16, 4, 512, 128, 512, 128);

CREATE TABLE gateway_labs (
    lab_id text PRIMARY KEY CHECK (lab_id ~ '^[a-z0-9][a-z0-9-]{0,62}$'),
    priority gateway_priority NOT NULL CHECK (priority <> 'playground'),
    prompt_tokens integer NOT NULL CHECK (prompt_tokens > 0),
    completion_tokens integer NOT NULL CHECK (completion_tokens > 0),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE gateway_user_caps (
    user_id uuid PRIMARY KEY,
    prompt_tokens integer NOT NULL CHECK (prompt_tokens > 0),
    completion_tokens integer NOT NULL CHECK (completion_tokens > 0),
    reason text NOT NULL CHECK (reason <> ''),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE gateway_lab_tokens (
    id uuid PRIMARY KEY,
    token_hash bytea NOT NULL UNIQUE CHECK (length(token_hash) = 32),
    user_id uuid NOT NULL,
    lab_id text NOT NULL CHECK (lab_id ~ '^[a-z0-9][a-z0-9-]{0,62}$'),
    expires_at timestamptz NOT NULL,
    revoked_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX gateway_lab_tokens_user_id_idx ON gateway_lab_tokens (user_id, expires_at);

CREATE TABLE gateway_usage (
    id uuid PRIMARY KEY,
    user_id uuid NOT NULL,
    lab_id text,
    priority gateway_priority NOT NULL,
    model text NOT NULL,
    outcome gateway_outcome NOT NULL,
    requested_completion_tokens integer CHECK (requested_completion_tokens > 0),
    granted_completion_tokens integer NOT NULL CHECK (granted_completion_tokens > 0),
    prompt_tokens integer NOT NULL CHECK (prompt_tokens >= 0),
    completion_tokens integer NOT NULL CHECK (completion_tokens >= 0),
    queue_wait_ms integer NOT NULL CHECK (queue_wait_ms >= 0),
    first_token_ms integer CHECK (first_token_ms >= 0),
    duration_ms integer NOT NULL CHECK (duration_ms >= 0),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX gateway_usage_created_at_idx ON gateway_usage (created_at);
CREATE INDEX gateway_usage_user_id_idx ON gateway_usage (user_id, created_at);
