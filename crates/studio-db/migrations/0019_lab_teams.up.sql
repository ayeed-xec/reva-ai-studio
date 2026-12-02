INSERT INTO role_assignments (id, user_id, role_id, scope, scope_id, source, created_at, updated_at)
SELECT gen_random_uuid(), labs_labs.owner_id, roles.id, 'lab', labs_labs.id, 'system',
       labs_labs.created_at, labs_labs.updated_at
FROM labs_labs
JOIN roles ON roles.key = 'lab_lead'
JOIN users ON users.id = labs_labs.owner_id
ON CONFLICT DO NOTHING;

ALTER TABLE labs_labs RENAME COLUMN owner_id TO created_by;
ALTER INDEX labs_labs_owner_id_idx RENAME TO labs_labs_created_by_idx;

DELETE FROM role_permissions
USING roles
WHERE roles.id = role_permissions.role_id
  AND roles.key = 'faculty'
  AND role_permissions.permission IN ('labs.author', 'labs.publish');

INSERT INTO role_permissions (role_id, permission)
SELECT id, 'labs.create' FROM roles WHERE key IN ('admin', 'faculty')
ON CONFLICT DO NOTHING;

INSERT INTO role_permissions (role_id, permission)
SELECT roles.id, permission
FROM roles
CROSS JOIN (VALUES ('labs.author'), ('labs.publish'), ('labs.manage_team')) AS lab_rights (permission)
WHERE roles.key = 'admin'
ON CONFLICT DO NOTHING;
