DELETE FROM role_permissions WHERE permission = 'gateway.use_research_models';

DELETE FROM role_permissions
USING roles
WHERE role_permissions.role_id = roles.id
  AND roles.key = 'researcher'
  AND role_permissions.permission = 'gateway.use';
