DELETE FROM role_permissions
WHERE permission = 'people.request_compute'
  AND role_id = (SELECT id FROM roles WHERE key = 'researcher');
