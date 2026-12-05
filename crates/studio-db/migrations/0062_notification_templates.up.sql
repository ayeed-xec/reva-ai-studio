INSERT INTO notifications_templates (id, topic, subject, body, created_at, updated_at)
VALUES
    (gen_random_uuid(), 'booking.confirmed', 'GPU booked: {{share}} from {{starts}}',
     'Your GPU share {{share}} is booked from {{starts}} to {{ends}}. Open Book a GPU in REVA AI Studio to start your session when it begins.', now(), now()),
    (gen_random_uuid(), 'finetune.run_finished', 'Your fine-tune run {{result}}',
     'Your fine-tune run ({{run}}) {{result}}. {{detail}} Open Fine-tune a model in REVA AI Studio to see the results.', now(), now()),
    (gen_random_uuid(), 'datasets.ready', 'Dataset ready: {{dataset}}',
     'Your dataset {{dataset}} is copied and ready for {{place}}.', now(), now()),
    (gen_random_uuid(), 'datasets.storage_decided', 'Your request for more dataset storage was {{decision}}',
     'Your request for more dataset storage was {{decision}}. {{extra}} {{note}}', now(), now())
ON CONFLICT (topic) DO NOTHING;

INSERT INTO notifications_templates (id, topic, subject, body, created_at, updated_at)
VALUES (gen_random_uuid(), 'notifications.test', 'A test message from REVA AI Studio',
        'This is the test you asked for. If you can read it, notifications reach you by {{channel}}.', now(), now())
ON CONFLICT (topic) DO NOTHING;
