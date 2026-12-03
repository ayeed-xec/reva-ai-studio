INSERT INTO role_permissions (role_id, permission)
SELECT id, 'people.request_compute' FROM roles WHERE key = 'researcher'
ON CONFLICT DO NOTHING;
