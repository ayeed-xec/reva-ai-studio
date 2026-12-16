CREATE TABLE notifications_inbox (
    id uuid PRIMARY KEY,
    user_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    delivery_id uuid,
    topic text NOT NULL,
    subject text NOT NULL,
    body text NOT NULL,
    reason text,
    created_at timestamptz NOT NULL,
    read_at timestamptz
);

CREATE INDEX notifications_inbox_user_idx ON notifications_inbox (user_id, created_at DESC);
CREATE UNIQUE INDEX notifications_inbox_delivery_idx ON notifications_inbox (delivery_id) WHERE delivery_id IS NOT NULL;

ALTER TABLE notifications_deliveries ADD COLUMN attachments jsonb;

CREATE TABLE insights_report_subscribers (
    user_id uuid PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    whole_studio boolean NOT NULL,
    named boolean NOT NULL,
    subscribed_at timestamptz NOT NULL
);

INSERT INTO role_permissions (role_id, permission)
SELECT roles.id, granted.permission
FROM (VALUES
    ('admin', 'insights.weekly_report'),
    ('management', 'insights.weekly_report'),
    ('faculty', 'insights.weekly_report')
) AS granted (role_key, permission)
JOIN roles ON roles.key = granted.role_key
ON CONFLICT DO NOTHING;

INSERT INTO notifications_templates (id, topic, subject, body, created_at, updated_at)
SELECT gen_random_uuid(), templates.topic, templates.subject, templates.body, now(), now()
FROM (VALUES
    ('insights.weekly_report', 'REVA AI Studio weekly report: week of {{week}}',
     E'The weekly report for {{scope}} is attached as an Excel workbook and a PDF.\n\nYou can also download it from the Weekly report tab in Reports. To stop these emails, turn off Email me the weekly report there.'),
    ('decisions.reservation_approved', 'Approved: {{what}}', E'{{what}} is approved.\n\n{{detail}}'),
    ('decisions.reservation_declined', 'Declined: {{what}}', E'{{what}} was declined.\n\n{{detail}}'),
    ('decisions.reservation_cancelled', 'Cancelled: {{what}}', E'{{what}} was cancelled.\n\n{{detail}}'),
    ('decisions.block_created', 'Booked for a class: {{what}}', E'{{what}} is booked.\n\n{{detail}}'),
    ('decisions.practice_approved', 'Practice time approved: {{what}}', E'{{what}} is approved.\n\n{{detail}}'),
    ('decisions.practice_declined', 'Practice time declined: {{what}}', E'{{what}} was declined.\n\n{{detail}}'),
    ('decisions.turn_soon', 'Your GPU turn starts in 5 minutes: {{what}}', E'{{what}} starts in 5 minutes.\n\n{{detail}}'),
    ('decisions.seat_given_away', 'Your seat was given to someone else: {{what}}', E'{{what}} was given to the next person waiting.\n\n{{detail}}'),
    ('decisions.batch_join_added', 'You were added to a batch', E'{{what}}\n\n{{detail}}'),
    ('decisions.batch_join_declined', 'Your batch request was declined', E'{{what}}\n\n{{detail}}'),
    ('decisions.grades_released', 'Grades released: {{what}}', E'Grades for {{what}} are released.\n\n{{detail}}')
) AS templates (topic, subject, body)
ON CONFLICT (topic) DO NOTHING;
