INSERT INTO role_permissions (role_id, permission)
SELECT roles.id, granted.permission
FROM (VALUES ('gateway.use'), ('gateway.use_research_models')) AS granted (permission)
JOIN roles ON roles.key = 'researcher'
ON CONFLICT DO NOTHING;
