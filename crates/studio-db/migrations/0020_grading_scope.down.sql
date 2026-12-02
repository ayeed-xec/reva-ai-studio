INSERT INTO role_permissions (role_id, permission)
SELECT id, 'grading.review' FROM roles WHERE key = 'faculty'
ON CONFLICT DO NOTHING;

DROP TABLE grading_extensions;

ALTER TABLE grading_submissions DROP COLUMN late;

DROP INDEX grading_assignments_cohort_id_idx;

ALTER TABLE grading_assignments DROP COLUMN due_at, DROP COLUMN cohort_id;
