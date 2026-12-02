UPDATE people_cohorts SET programme = 'Not set' WHERE programme IS NULL;
ALTER TABLE people_cohorts ALTER COLUMN programme SET NOT NULL;

DELETE FROM role_permissions
USING roles
WHERE roles.id = role_permissions.role_id
  AND roles.key IN ('batch_teacher', 'teaching_assistant')
  AND role_permissions.permission = 'people.view_own_cohorts';

CREATE TABLE people_cohort_faculty (
    cohort_id uuid NOT NULL REFERENCES people_cohorts (id) ON DELETE CASCADE,
    faculty_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (cohort_id, faculty_id)
);

CREATE INDEX people_cohort_faculty_faculty_id_idx ON people_cohort_faculty (faculty_id);

INSERT INTO people_cohort_faculty (cohort_id, faculty_id, created_at, updated_at)
SELECT role_assignments.scope_id, role_assignments.user_id, role_assignments.created_at,
       role_assignments.updated_at
FROM role_assignments
JOIN roles ON roles.id = role_assignments.role_id
JOIN people_cohorts ON people_cohorts.id = role_assignments.scope_id
WHERE roles.key = 'batch_teacher' AND role_assignments.scope = 'batch';

DELETE FROM role_assignments
USING roles
WHERE roles.id = role_assignments.role_id AND roles.key = 'batch_teacher';
