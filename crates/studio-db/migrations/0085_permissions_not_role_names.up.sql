INSERT INTO role_permissions (role_id, permission)
SELECT roles.id, granted.permission
FROM (VALUES
    ('faculty', 'people.teach'),
    ('researcher', 'compute.research'),
    ('faculty', 'compute.research'),
    ('admin', 'compute.research'),
    ('researcher', 'compute.research_finetune')
) AS granted (role, permission)
JOIN roles ON roles.key = granted.role
ON CONFLICT DO NOTHING;

DELETE FROM role_permissions
USING roles
WHERE role_permissions.role_id = roles.id
  AND roles.key = 'student'
  AND role_permissions.permission = 'booking.book_researcher_slice'
  AND EXISTS (
      SELECT 1 FROM studio_settings
      WHERE studio_settings.name = 'features.booking'
        AND studio_settings.value -> 'policy' -> 'booking.students_see' = 'false'::jsonb
  );

DELETE FROM role_permissions
USING roles, studio_settings
WHERE role_permissions.role_id = roles.id
  AND role_permissions.permission = 'kaggle.gpu'
  AND studio_settings.name = 'features.kaggle'
  AND (
      (roles.key = 'student'
       AND studio_settings.value -> 'policy' ->> 'kaggle.gpu_runs' IN ('researchers', 'nobody'))
      OR (roles.key IN ('researcher', 'faculty', 'admin')
          AND studio_settings.value -> 'policy' ->> 'kaggle.gpu_runs' IN ('students', 'nobody'))
  );
