ALTER TABLE notebooks_versions ADD COLUMN autosave boolean NOT NULL DEFAULT false;

UPDATE notebooks_versions SET autosave = true WHERE kind = 'manual' AND note = 'Saved automatically';
