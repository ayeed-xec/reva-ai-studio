DELETE FROM role_permissions WHERE permission IN ('settings.features', 'extensions.install');

DELETE FROM studio_settings WHERE name LIKE 'features.%';

DROP TABLE studio_feature_changes;
