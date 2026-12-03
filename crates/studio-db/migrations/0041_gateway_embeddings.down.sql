DROP TABLE gateway_models_off;

DELETE FROM gateway_usage WHERE kind = 'embedding';

ALTER TABLE gateway_usage
    DROP CONSTRAINT gateway_usage_granted_by_kind,
    ALTER COLUMN granted_completion_tokens SET NOT NULL,
    DROP COLUMN kind;

DROP TYPE gateway_request_kind;
