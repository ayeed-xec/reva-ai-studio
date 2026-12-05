INSERT INTO role_permissions (role_id, permission)
SELECT roles.id, 'notebooks.open'
FROM roles
WHERE roles.key IN ('admin', 'faculty')
ON CONFLICT DO NOTHING;
