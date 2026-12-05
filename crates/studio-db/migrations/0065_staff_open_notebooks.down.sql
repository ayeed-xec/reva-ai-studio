DELETE FROM role_permissions
USING roles
WHERE role_permissions.role_id = roles.id
  AND roles.key IN ('admin', 'faculty')
  AND role_permissions.permission = 'notebooks.open';
