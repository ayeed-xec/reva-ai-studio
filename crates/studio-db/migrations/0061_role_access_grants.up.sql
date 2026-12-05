INSERT INTO role_permissions (role_id, permission)
SELECT roles.id, grants.permission
FROM roles
JOIN (VALUES
    ('faculty', 'gateway.use'),
    ('admin', 'gateway.use'),
    ('researcher', 'releases.view')
) AS grants (role_key, permission) ON grants.role_key = roles.key
ON CONFLICT DO NOTHING;
