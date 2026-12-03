DELETE FROM role_permissions WHERE permission = 'notebooks.view_student_versions';

DROP TABLE notebooks_versions;
DROP TYPE notebooks_version_kind;
