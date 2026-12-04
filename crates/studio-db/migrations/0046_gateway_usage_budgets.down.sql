DELETE FROM notifications_templates WHERE topic = 'gateway.budget_warning';
DELETE FROM role_permissions WHERE permission IN ('gateway.view_own_usage', 'gateway.view_batch_usage');

DROP VIEW gateway_people_batches;
DROP VIEW gateway_people;
DROP VIEW gateway_batches;
DROP TABLE gateway_budget_changes;
DROP TABLE gateway_budget_spend;
DROP TABLE gateway_budgets;
DROP TABLE gateway_usage_daily;

DELETE FROM gateway_usage WHERE source = 'chat';
DROP INDEX gateway_usage_access_key_idx;

ALTER TABLE gateway_usage
    DROP CONSTRAINT gateway_usage_queued_unless_chat,
    ALTER COLUMN priority SET NOT NULL,
    DROP COLUMN access_key_id,
    DROP COLUMN tier,
    DROP COLUMN source;

DROP TYPE gateway_budget_measure;
DROP TYPE gateway_budget_period;
DROP TYPE gateway_budget_scope;
DROP TYPE gateway_usage_source;
