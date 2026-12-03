ALTER TABLE admin_settings
    ADD COLUMN prompt_retention_days integer NOT NULL DEFAULT 30 CHECK (prompt_retention_days BETWEEN 1 AND 365);
