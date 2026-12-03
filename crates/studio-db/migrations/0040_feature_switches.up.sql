CREATE TABLE studio_feature_changes (
    id uuid PRIMARY KEY,
    feature text NOT NULL CHECK (feature <> ''),
    field text NOT NULL CHECK (field <> ''),
    before jsonb NOT NULL,
    after jsonb NOT NULL,
    changed_at timestamptz NOT NULL,
    changed_by uuid NOT NULL REFERENCES users (id)
);

CREATE INDEX studio_feature_changes_feature_idx ON studio_feature_changes (feature, changed_at);

INSERT INTO role_permissions (role_id, permission)
SELECT id, 'settings.features' FROM roles WHERE key = 'admin'
ON CONFLICT DO NOTHING;

INSERT INTO role_permissions (role_id, permission)
SELECT id, 'extensions.install' FROM roles WHERE key IN ('admin', 'faculty')
ON CONFLICT DO NOTHING;
