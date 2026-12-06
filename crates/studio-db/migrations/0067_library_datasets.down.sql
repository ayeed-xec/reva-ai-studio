DELETE FROM datasets_audit WHERE action = 'imported';
ALTER TABLE datasets_audit DROP CONSTRAINT datasets_audit_action_check;
ALTER TABLE datasets_audit ADD CONSTRAINT datasets_audit_action_check
    CHECK (action IN ('hidden', 'shown'));
UPDATE datasets_versions SET origin = 'upload' WHERE origin = 'library';
DELETE FROM datasets_uploads WHERE origin = 'library';
ALTER TABLE datasets_uploads DROP CONSTRAINT datasets_uploads_origin_check;
ALTER TABLE datasets_uploads ADD CONSTRAINT datasets_uploads_origin_check
    CHECK (origin IN ('upload', 'onedrive', 'kaggle'));
ALTER TABLE datasets_versions DROP CONSTRAINT datasets_versions_origin_check;
ALTER TABLE datasets_versions ADD CONSTRAINT datasets_versions_origin_check
    CHECK (origin IN ('upload', 'onedrive', 'kaggle'));
