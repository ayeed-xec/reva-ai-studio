INSERT INTO role_permissions (role_id, permission, created_at, updated_at)
SELECT id, 'notebooks.open', now(), now()
FROM roles
WHERE key = 'student'
ON CONFLICT DO NOTHING;
