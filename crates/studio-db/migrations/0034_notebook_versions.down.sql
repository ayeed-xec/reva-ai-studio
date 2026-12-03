DELETE FROM role_permissions WHERE permission = 'notebooks.view_student_versions';

DROP TABLE notebook_versions;
DROP TYPE notebook_version_kind;
