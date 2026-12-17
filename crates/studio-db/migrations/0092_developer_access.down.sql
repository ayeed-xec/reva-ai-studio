DROP VIEW gateway_key_people;
DROP VIEW gateway_roles;
DROP TABLE gateway_key_usage_daily;
DROP TABLE gateway_key_role_budgets;
DROP TABLE gateway_key_settings;

DROP INDEX gateway_access_keys_expiry_idx;

ALTER TABLE gateway_access_keys
    DROP COLUMN expiry_noted_at,
    DROP COLUMN revoke_reason,
    DROP COLUMN revoked_by;

DELETE FROM role_permissions
USING roles
WHERE role_permissions.role_id = roles.id
  AND roles.key IN ('management', 'inference_only')
  AND role_permissions.permission = 'gateway.use';
