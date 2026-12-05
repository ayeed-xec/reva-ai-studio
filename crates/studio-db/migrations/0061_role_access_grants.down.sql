DELETE FROM role_permissions
USING roles
WHERE role_permissions.role_id = roles.id
  AND (roles.key, role_permissions.permission) IN (
      ('faculty', 'gateway.use'),
      ('admin', 'gateway.use'),
      ('researcher', 'releases.view')
  );
