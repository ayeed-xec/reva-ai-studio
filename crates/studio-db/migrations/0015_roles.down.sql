CREATE TYPE persona AS ENUM ('student', 'faculty', 'researcher', 'admin');

ALTER TABLE users ADD COLUMN persona persona;

UPDATE users SET persona = coalesce(
    (SELECT roles.key::persona
     FROM role_assignments JOIN roles ON roles.id = role_assignments.role_id
     WHERE role_assignments.user_id = users.id
       AND role_assignments.scope = 'global'
       AND roles.key IN ('admin', 'faculty', 'researcher', 'student')
     ORDER BY array_position(ARRAY['admin', 'faculty', 'researcher', 'student'], roles.key)
     LIMIT 1),
    'student'
);

ALTER TABLE users ALTER COLUMN persona SET NOT NULL;

DROP TABLE role_changes;
DROP TABLE role_assignments;
DROP TABLE role_permissions;
DROP TABLE roles;
DROP TYPE role_source;
DROP TYPE role_scope;
