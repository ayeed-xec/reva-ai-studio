ALTER TABLE planner_reservations ADD COLUMN IF NOT EXISTS lab_id uuid;
ALTER TABLE planner_reservations ADD COLUMN IF NOT EXISTS lab_version integer;

INSERT INTO role_permissions (role_id, permission)
SELECT roles.id, grants.permission
FROM roles
JOIN (VALUES
    ('admin', 'planner.view'),
    ('admin', 'planner.book'),
    ('admin', 'planner.request'),
    ('admin', 'planner.manage'),
    ('faculty', 'planner.view'),
    ('faculty', 'planner.book'),
    ('student', 'planner.view'),
    ('student', 'planner.request')
) AS grants (role_key, permission) ON grants.role_key = roles.key
ON CONFLICT DO NOTHING;
