INSERT INTO role_assignments (id, user_id, role_id, scope, scope_id, source, created_at, updated_at)
SELECT gen_random_uuid(), people_cohort_faculty.faculty_id, roles.id, 'batch',
       people_cohort_faculty.cohort_id, 'admin', people_cohort_faculty.created_at,
       people_cohort_faculty.updated_at
FROM people_cohort_faculty
JOIN roles ON roles.key = 'batch_teacher'
ON CONFLICT DO NOTHING;

DROP TABLE people_cohort_faculty;

INSERT INTO role_permissions (role_id, permission)
SELECT id, 'people.view_own_cohorts' FROM roles WHERE key IN ('batch_teacher', 'teaching_assistant')
ON CONFLICT DO NOTHING;

ALTER TABLE people_cohorts ALTER COLUMN programme DROP NOT NULL;
