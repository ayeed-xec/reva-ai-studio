INSERT INTO role_permissions (role_id, permission)
SELECT roles.id, 'finetune.run'
FROM roles
WHERE roles.key = 'student'
ON CONFLICT DO NOTHING;
