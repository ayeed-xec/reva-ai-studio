ALTER TABLE admin_settings DROP COLUMN admin_contact;

DELETE FROM role_permissions WHERE permission = 'people.list_faculty';
