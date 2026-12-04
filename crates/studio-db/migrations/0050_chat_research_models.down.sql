DELETE FROM role_permissions
USING roles
WHERE role_permissions.role_id = roles.id
  AND (roles.key, role_permissions.permission) IN (('researcher', 'chat.use'), ('admin', 'gateway.use_research_models'));
