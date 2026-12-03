DROP INDEX users_email_lower_idx;

ALTER TABLE users
    DROP COLUMN disabled_at,
    DROP COLUMN signed_in_at;
