ALTER TABLE users
    ADD COLUMN signed_in_at timestamptz,
    ADD COLUMN disabled_at timestamptz;

UPDATE users
SET signed_in_at = (SELECT max(sessions.created_at) FROM sessions WHERE sessions.user_id = users.id);

CREATE INDEX users_email_lower_idx ON users (lower(email));
