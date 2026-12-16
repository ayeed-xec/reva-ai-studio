DELETE FROM role_permissions
WHERE permission IN ('planner.view', 'planner.book', 'planner.request', 'planner.manage');

ALTER TABLE planner_reservations DROP COLUMN IF EXISTS lab_version;
ALTER TABLE planner_reservations DROP COLUMN IF EXISTS lab_id;
