DELETE FROM role_permissions WHERE permission = 'labs.edit_library';

DROP TABLE labs_library_visibility;

UPDATE labs_labs
SET library_id = NULL, library_version = NULL
FROM labs_library_versions
WHERE labs_library_versions.library_id = labs_labs.library_id
  AND labs_library_versions.version = labs_labs.library_version
  AND labs_library_versions.upload_id IS NULL;

DELETE FROM labs_library_versions WHERE upload_id IS NULL;

ALTER TABLE labs_library_versions
    DROP CONSTRAINT labs_library_versions_change_check,
    DROP COLUMN restored_from,
    DROP COLUMN created_by,
    DROP COLUMN change,
    ALTER COLUMN upload_id SET NOT NULL;

DROP TYPE labs_library_change;
