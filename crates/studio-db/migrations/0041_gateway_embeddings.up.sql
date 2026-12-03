CREATE TYPE gateway_request_kind AS ENUM ('chat', 'embedding');

ALTER TABLE gateway_usage
    ADD COLUMN kind gateway_request_kind NOT NULL DEFAULT 'chat',
    ALTER COLUMN granted_completion_tokens DROP NOT NULL,
    ADD CONSTRAINT gateway_usage_granted_by_kind CHECK ((kind = 'chat') = (granted_completion_tokens IS NOT NULL));

CREATE TABLE gateway_models_off (
    model text PRIMARY KEY CHECK (model <> ''),
    turned_off_by uuid NOT NULL,
    turned_off_at timestamptz NOT NULL
);
