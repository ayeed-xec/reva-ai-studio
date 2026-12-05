DELETE FROM notifications_templates
WHERE topic IN ('booking.confirmed', 'finetune.run_finished', 'datasets.ready', 'datasets.storage_decided', 'notifications.test');
