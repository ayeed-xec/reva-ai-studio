DELETE FROM notifications_templates
WHERE topic IN ('teaching.new_lab', 'teaching.due_soon', 'teaching.grades_released');

DROP TABLE notifications_due_soon;
