DELETE FROM role_permissions WHERE permission LIKE 'datasets.%';

ALTER TABLE queue_jobs DROP COLUMN datasets;

DROP TABLE datasets_onedrive_imports;
DROP TABLE datasets_onedrive_pending;
DROP TABLE datasets_onedrive_links;
DROP TABLE datasets_storage_requests;
DROP TABLE datasets_people;
DROP TABLE datasets_uploads;
DROP TABLE datasets_audit;
DROP TABLE datasets_in_notebooks;
DROP TABLE datasets_batches;
DROP TABLE datasets_versions;
DROP TABLE datasets_entries;
