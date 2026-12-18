ALTER TABLE gateway_settings
    ADD COLUMN max_waiting integer NOT NULL DEFAULT 1024 CHECK (max_waiting BETWEEN 1 AND 16384),
    ADD COLUMN per_user_waiting integer NOT NULL DEFAULT 16 CHECK (per_user_waiting BETWEEN 1 AND 256),
    ADD CONSTRAINT gateway_settings_per_user_waiting_within_queue CHECK (per_user_waiting <= max_waiting),
    DROP CONSTRAINT gateway_settings_queue_budget_seconds_check,
    ADD CONSTRAINT gateway_settings_queue_budget_seconds_check CHECK (queue_budget_seconds BETWEEN 1 AND 1800);
