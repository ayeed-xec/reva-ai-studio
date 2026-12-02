CREATE TYPE role_scope AS ENUM ('global', 'batch', 'lab');
CREATE TYPE role_source AS ENUM ('directory', 'admin', 'system');

CREATE TABLE roles (
    id uuid PRIMARY KEY,
    key text NOT NULL UNIQUE CHECK (key ~ '^[a-z][a-z0-9_]{1,39}$'),
    name text NOT NULL CHECK (btrim(name) = name AND name <> ''),
    description text NOT NULL,
    scope role_scope NOT NULL,
    builtin boolean NOT NULL DEFAULT false,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE UNIQUE INDEX roles_name_ci ON roles (lower(name));

CREATE TABLE role_permissions (
    role_id uuid NOT NULL REFERENCES roles (id) ON DELETE CASCADE,
    permission text NOT NULL CHECK (permission ~ '^[a-z]+\.[a-z_]+$'),
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (role_id, permission)
);

CREATE TABLE role_assignments (
    id uuid PRIMARY KEY,
    user_id uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    role_id uuid NOT NULL REFERENCES roles (id) ON DELETE RESTRICT,
    scope role_scope NOT NULL,
    scope_id uuid,
    source role_source NOT NULL,
    granted_by uuid REFERENCES users (id),
    expires_at timestamptz,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CHECK ((scope = 'global') = (scope_id IS NULL)),
    UNIQUE NULLS NOT DISTINCT (user_id, role_id, scope, scope_id)
);

CREATE INDEX role_assignments_user_idx ON role_assignments (user_id);
CREATE INDEX role_assignments_scope_idx ON role_assignments (scope, scope_id);
CREATE INDEX role_assignments_role_idx ON role_assignments (role_id);

CREATE TABLE role_changes (
    id uuid PRIMARY KEY,
    actor_id uuid REFERENCES users (id),
    request_id text NOT NULL,
    action text NOT NULL CHECK (action IN ('role_created', 'role_edited', 'role_deleted', 'assigned', 'unassigned', 'expired', 'directory_sync', 'kept_last_admin')),
    role_id uuid,
    role_name text NOT NULL,
    user_id uuid,
    scope role_scope,
    scope_id uuid,
    detail jsonb NOT NULL,
    at timestamptz NOT NULL,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE INDEX role_changes_at_idx ON role_changes (at);

INSERT INTO roles (id, key, name, description, scope, builtin) VALUES
    (gen_random_uuid(), 'admin', 'Admin', 'Runs the studio: people, roles, GPUs, models and settings.', 'global', true),
    (gen_random_uuid(), 'faculty', 'Faculty', 'Teaches: builds labs, publishes them to batches and reviews grades.', 'global', true),
    (gen_random_uuid(), 'student', 'Student', 'Learns: opens labs, submits work and books student GPU time.', 'global', true),
    (gen_random_uuid(), 'researcher', 'Researcher', 'Researches: books research GPUs and runs fine-tuning.', 'global', true),
    (gen_random_uuid(), 'lab_lead', 'Lab lead', 'Leads one lab: edits it, publishes it and releases its grades.', 'lab', true),
    (gen_random_uuid(), 'lab_teacher', 'Lab teacher', 'Teaches one lab: publishes it to the batches they teach.', 'lab', true),
    (gen_random_uuid(), 'batch_teacher', 'Batch teacher', 'Teaches one batch: publishes labs to it, keeps its roster and releases its grades.', 'batch', true),
    (gen_random_uuid(), 'teaching_assistant', 'Teaching assistant', 'Helps one batch: sees the roster and reviews scores, but cannot publish or release grades.', 'batch', true);

INSERT INTO role_permissions (role_id, permission)
SELECT roles.id, granted.permission
FROM (VALUES
    ('student', 'labs.open'),
    ('student', 'notebooks.open'),
    ('student', 'grading.submit'),
    ('student', 'gateway.use'),
    ('student', 'booking.book_student_slice'),
    ('student', 'people.request_compute'),
    ('student', 'shell.navigate'),
    ('student', 'chat.use'),
    ('student', 'releases.view'),
    ('student', 'notifications.set_preferences'),
    ('faculty', 'labs.author'),
    ('faculty', 'labs.publish'),
    ('faculty', 'labs.create'),
    ('faculty', 'grading.review'),
    ('faculty', 'people.endorse_request'),
    ('faculty', 'shell.navigate'),
    ('faculty', 'chat.use'),
    ('faculty', 'releases.view'),
    ('faculty', 'people.view_own_cohorts'),
    ('faculty', 'notifications.set_preferences'),
    ('faculty', 'booking.book_student_slice'),
    ('researcher', 'booking.book_researcher_slice'),
    ('researcher', 'booking.queue_job'),
    ('researcher', 'finetune.run'),
    ('researcher', 'finetune.run_research'),
    ('researcher', 'queue.submit'),
    ('researcher', 'shell.navigate'),
    ('researcher', 'notifications.set_preferences'),
    ('admin', 'booking.manage'),
    ('admin', 'queue.approve_window'),
    ('admin', 'clusterops.read'),
    ('admin', 'clusterops.write'),
    ('admin', 'clusterops.high_risk'),
    ('admin', 'people.approve_request'),
    ('admin', 'queue.approve_window'),
    ('admin', 'clusterops.read'),
    ('admin', 'clusterops.write'),
    ('admin', 'clusterops.high_risk'),
    ('admin', 'monitoring.view'),
    ('admin', 'monitoring.acknowledge'),
    ('admin', 'gateway.configure'),
    ('admin', 'shell.navigate'),
    ('admin', 'chat.use'),
    ('admin', 'releases.view'),
    ('admin', 'people.list_users'),
    ('admin', 'admin.configure'),
    ('admin', 'admin.view_audit'),
    ('admin', 'people.manage_cohorts'),
    ('admin', 'notifications.set_preferences'),
    ('admin', 'notifications.configure'),
    ('admin', 'labs.create'),
    ('admin', 'labs.author'),
    ('admin', 'labs.publish'),
    ('admin', 'grading.review'),
    ('admin', 'grading.release'),
    ('admin', 'grading.extend'),
    ('admin', 'people.view_roster'),
    ('admin', 'people.import_roster'),
    ('admin', 'roles.view'),
    ('admin', 'roles.manage'),
    ('lab_lead', 'labs.author'),
    ('lab_lead', 'labs.publish'),
    ('lab_lead', 'labs.manage_team'),
    ('lab_lead', 'grading.review'),
    ('lab_lead', 'grading.release'),
    ('lab_lead', 'grading.extend'),
    ('lab_teacher', 'labs.publish'),
    ('batch_teacher', 'labs.publish'),
    ('batch_teacher', 'people.view_roster'),
    ('batch_teacher', 'people.import_roster'),
    ('batch_teacher', 'grading.review'),
    ('batch_teacher', 'grading.release'),
    ('batch_teacher', 'grading.extend'),
    ('teaching_assistant', 'people.view_roster'),
    ('teaching_assistant', 'grading.review')
) AS granted (role_key, permission)
JOIN roles ON roles.key = granted.role_key;

INSERT INTO role_assignments (id, user_id, role_id, scope, source)
SELECT gen_random_uuid(), users.id, roles.id, 'global',
       CASE WHEN EXISTS (SELECT 1 FROM oidc_identities WHERE oidc_identities.user_id = users.id)
            THEN 'directory'::role_source ELSE 'system'::role_source END
FROM users JOIN roles ON roles.key = users.persona::text;

ALTER TABLE users DROP COLUMN persona;
DROP TYPE persona;
