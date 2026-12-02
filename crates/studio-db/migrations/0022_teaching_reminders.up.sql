CREATE TABLE notifications_due_soon (
    assignment_id uuid PRIMARY KEY,
    batch_id uuid NOT NULL,
    title text NOT NULL CHECK (title <> ''),
    due_at timestamptz NOT NULL,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL
);

INSERT INTO notifications_templates (id, topic, subject, body, created_at, updated_at)
VALUES
    (gen_random_uuid(), 'teaching.new_lab', 'New lab: {{lab}}',
     'A new lab, {{lab}}, is open for {{batch}} and is due {{time}}.', now(), now()),
    (gen_random_uuid(), 'teaching.due_soon', 'Due in 24 hours: {{lab}}',
     'The lab {{lab}} for {{batch}} is due in 24 hours, at {{time}}.', now(), now()),
    (gen_random_uuid(), 'teaching.grades_released', 'Grades released: {{lab}}',
     'Grades for the lab {{lab}} were released to {{batch}} on {{time}}.', now(), now())
ON CONFLICT (topic) DO NOTHING;
