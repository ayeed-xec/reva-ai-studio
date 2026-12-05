DELETE FROM role_permissions
USING roles
WHERE role_permissions.role_id = roles.id
  AND roles.key = 'student'
  AND role_permissions.permission = 'finetune.run';
