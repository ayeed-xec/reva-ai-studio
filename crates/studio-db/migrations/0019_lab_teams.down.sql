DELETE FROM role_permissions
USING roles
WHERE roles.id = role_permissions.role_id
  AND roles.key = 'admin'
  AND role_permissions.permission = 'labs.manage_team';

INSERT INTO role_permissions (role_id, permission)
SELECT roles.id, permission
FROM roles
CROSS JOIN (VALUES ('labs.author'), ('labs.publish')) AS lab_rights (permission)
WHERE roles.key = 'faculty'
ON CONFLICT DO NOTHING;

ALTER INDEX labs_labs_created_by_idx RENAME TO labs_labs_owner_id_idx;
ALTER TABLE labs_labs RENAME COLUMN created_by TO owner_id;

UPDATE labs_labs
SET owner_id = earliest.user_id
FROM (
    SELECT DISTINCT ON (role_assignments.scope_id) role_assignments.scope_id, role_assignments.user_id
    FROM role_assignments
    JOIN roles ON roles.id = role_assignments.role_id
    WHERE roles.key = 'lab_lead' AND role_assignments.scope = 'lab'
    ORDER BY role_assignments.scope_id, role_assignments.created_at, role_assignments.id
) AS earliest
WHERE earliest.scope_id = labs_labs.id;

DELETE FROM role_assignments
USING roles
WHERE roles.id = role_assignments.role_id
  AND roles.key IN ('lab_lead', 'lab_teacher')
  AND role_assignments.scope = 'lab';
