ALTER TABLE local_accounts ADD COLUMN emergency boolean NOT NULL DEFAULT false;

UPDATE local_accounts
   SET emergency = true
  FROM users
 WHERE users.id = local_accounts.user_id
   AND users.display_name = 'Emergency administrator';
