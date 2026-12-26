ALTER TABLE finetune_runs ADD COLUMN continued_from uuid REFERENCES finetune_runs (id) ON DELETE SET NULL;
