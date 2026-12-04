DELETE FROM notifications_templates WHERE topic = 'models.request_decided';
DELETE FROM role_permissions WHERE permission LIKE 'models.%';

DROP TABLE models_events;
DROP TABLE models_requests;
DROP TABLE models_engines;
DROP TABLE models_files;
DROP TABLE models_entries;

DROP TYPE models_request_state;
DROP TYPE models_audience;
DROP TYPE models_engine_state;
DROP TYPE models_source;
DROP TYPE models_state;
