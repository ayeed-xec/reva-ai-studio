INSERT INTO role_permissions (role_id, permission)
SELECT DISTINCT role_id, 'people.list_faculty'
FROM role_permissions
WHERE permission IN ('labs.manage_team', 'people.manage_cohorts')
ON CONFLICT DO NOTHING;

ALTER TABLE admin_settings
    ADD COLUMN admin_contact text NOT NULL DEFAULT '' CHECK (char_length(admin_contact) <= 200);
