DELETE FROM role_permissions WHERE permission = 'admin.view_backups';

DROP TABLE backup_runs;

DROP TYPE backup_outcome;
