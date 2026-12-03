DELETE FROM role_permissions WHERE permission IN ('labs.browse_library', 'labs.manage_library');

DROP INDEX labs_labs_library_id_idx;

ALTER TABLE labs_labs
    DROP CONSTRAINT labs_labs_library_source_fkey,
    DROP CONSTRAINT labs_labs_library_source_check,
    DROP COLUMN library_version,
    DROP COLUMN library_id;

DROP TABLE labs_library_versions;
DROP TABLE labs_library_labs;
DROP TABLE labs_library_uploads;
DROP TYPE labs_library_track;
DROP TYPE labs_library_status;
