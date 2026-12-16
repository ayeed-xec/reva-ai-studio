DELETE FROM notifications_templates
WHERE topic = 'insights.weekly_report' OR topic LIKE 'decisions.%';

DELETE FROM role_permissions WHERE permission = 'insights.weekly_report';

DROP TABLE insights_report_subscribers;

ALTER TABLE notifications_deliveries DROP COLUMN attachments;

DROP TABLE notifications_inbox;
