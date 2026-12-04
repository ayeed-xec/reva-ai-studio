INSERT INTO role_permissions (role_id, permission)
SELECT roles.id, granted.permission
FROM (VALUES ('researcher', 'chat.use'), ('admin', 'gateway.use_research_models')) AS granted (role, permission)
JOIN roles ON roles.key = granted.role
ON CONFLICT DO NOTHING;
