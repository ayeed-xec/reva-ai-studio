INSERT INTO roles (id, key, name, description, scope, builtin) VALUES
    (gen_random_uuid(), 'inference_only', 'Inference only',
     'Uses AI chat with the class model and nothing else: no labs, notebooks, datasets or GPU time.', 'global', true);

INSERT INTO role_permissions (role_id, permission)
SELECT roles.id, granted.permission
FROM (VALUES
    ('chat.use'),
    ('shell.navigate'),
    ('gateway.view_own_usage'),
    ('notifications.set_preferences'),
    ('releases.view')
) AS granted (permission)
JOIN roles ON roles.key = 'inference_only';

CREATE TABLE sign_in_groups (
    group_id text PRIMARY KEY CHECK (group_id <> ''),
    role_key text NOT NULL REFERENCES roles (key) ON UPDATE CASCADE ON DELETE CASCADE,
    saved_at timestamptz NOT NULL,
    saved_by uuid NOT NULL REFERENCES users (id)
);
