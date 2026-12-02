DELETE FROM role_permissions
WHERE permission = 'notebooks.open'
  AND role_id IN (SELECT id FROM roles WHERE key = 'student');
