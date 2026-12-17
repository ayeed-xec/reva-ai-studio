DROP TABLE sign_in_groups;

DELETE FROM studio_settings WHERE name = 'sign_in.rules';
DELETE FROM role_assignments WHERE role_id IN (SELECT id FROM roles WHERE key = 'inference_only');
DELETE FROM roles WHERE key = 'inference_only';
