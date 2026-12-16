INSERT INTO notifications_templates (id, topic, subject, body, created_at, updated_at)
VALUES (gen_random_uuid(), 'decisions.turn_stranded', 'Your GPU turn lost its GPU: {{what}}', E'{{detail}}', now(), now())
ON CONFLICT (topic) DO NOTHING;
