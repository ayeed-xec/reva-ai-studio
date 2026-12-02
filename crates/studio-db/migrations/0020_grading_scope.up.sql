ALTER TABLE grading_assignments ADD COLUMN cohort_id uuid, ADD COLUMN due_at timestamptz;

UPDATE grading_assignments
SET cohort_id = labs_assignments.cohort_id, due_at = labs_assignments.due_at
FROM labs_assignments
WHERE labs_assignments.id = grading_assignments.assignment_id;

ALTER TABLE grading_assignments
    ALTER COLUMN cohort_id SET NOT NULL,
    ALTER COLUMN due_at SET NOT NULL;

CREATE INDEX grading_assignments_cohort_id_idx ON grading_assignments (cohort_id);

ALTER TABLE grading_submissions ADD COLUMN late boolean NOT NULL DEFAULT false;

UPDATE grading_submissions
SET late = grading_submissions.created_at > grading_assignments.due_at
FROM grading_assignments
WHERE grading_assignments.assignment_id = grading_submissions.assignment_id;

CREATE TABLE grading_extensions (
    assignment_id uuid NOT NULL REFERENCES grading_assignments (assignment_id) ON DELETE CASCADE,
    student_id uuid NOT NULL,
    due_at timestamptz NOT NULL,
    reason text NOT NULL CHECK (btrim(reason) <> ''),
    granted_by uuid NOT NULL,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    PRIMARY KEY (assignment_id, student_id)
);

DELETE FROM role_permissions
USING roles
WHERE roles.id = role_permissions.role_id
  AND roles.key = 'faculty'
  AND role_permissions.permission = 'grading.review';
