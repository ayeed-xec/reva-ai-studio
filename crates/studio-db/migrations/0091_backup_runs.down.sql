DELETE FROM role_permissions WHERE permission = 'admin.view_backups';

DROP TABLE admin_backup_runs;

DROP TYPE admin_backup_outcome;
