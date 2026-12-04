DELETE FROM role_permissions WHERE permission LIKE 'kaggle.%';

DROP TABLE kaggle_run_files;
DROP TABLE kaggle_runs;
DROP TABLE kaggle_imports;
DROP TABLE kaggle_accounts;

DELETE FROM datasets_versions WHERE origin = 'kaggle';
DELETE FROM datasets_uploads WHERE origin = 'kaggle';
ALTER TABLE datasets_uploads DROP CONSTRAINT datasets_uploads_origin_check;
ALTER TABLE datasets_uploads ADD CONSTRAINT datasets_uploads_origin_check
    CHECK (origin IN ('upload', 'onedrive'));
ALTER TABLE datasets_versions DROP CONSTRAINT datasets_versions_origin_check;
ALTER TABLE datasets_versions ADD CONSTRAINT datasets_versions_origin_check
    CHECK (origin IN ('upload', 'onedrive'));
