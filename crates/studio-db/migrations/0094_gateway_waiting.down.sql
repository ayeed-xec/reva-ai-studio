UPDATE gateway_settings SET queue_budget_seconds = 300 WHERE queue_budget_seconds > 300;
ALTER TABLE gateway_settings
    DROP CONSTRAINT gateway_settings_queue_budget_seconds_check,
    ADD CONSTRAINT gateway_settings_queue_budget_seconds_check CHECK (queue_budget_seconds BETWEEN 1 AND 300),
    DROP CONSTRAINT gateway_settings_per_user_waiting_within_queue,
    DROP COLUMN per_user_waiting,
    DROP COLUMN max_waiting;
