CREATE TYPE gateway_usage_source AS ENUM ('chat', 'playground', 'lab', 'api_key', 'embeddings');
CREATE TYPE gateway_budget_scope AS ENUM ('role', 'batch', 'person');
CREATE TYPE gateway_budget_period AS ENUM ('day', 'month');
CREATE TYPE gateway_budget_measure AS ENUM ('input', 'output', 'total');

ALTER TABLE gateway_usage
    ADD COLUMN source gateway_usage_source,
    ADD COLUMN tier text CHECK (tier IN ('student', 'researcher')),
    ADD COLUMN access_key_id uuid,
    ALTER COLUMN priority DROP NOT NULL;

UPDATE gateway_usage SET source = CASE
    WHEN kind = 'embedding' THEN 'embeddings'::gateway_usage_source
    WHEN lab_id IS NOT NULL THEN 'lab'::gateway_usage_source
    ELSE 'playground'::gateway_usage_source
END;

ALTER TABLE gateway_usage
    ALTER COLUMN source SET NOT NULL,
    ADD CONSTRAINT gateway_usage_queued_unless_chat CHECK ((source = 'chat') = (priority IS NULL));

CREATE INDEX gateway_usage_access_key_idx ON gateway_usage (access_key_id, created_at) WHERE access_key_id IS NOT NULL;

CREATE TABLE gateway_usage_daily (
    day date NOT NULL,
    user_id uuid NOT NULL,
    source gateway_usage_source NOT NULL,
    model text NOT NULL,
    lab_id text NOT NULL DEFAULT '',
    requests bigint NOT NULL DEFAULT 0 CHECK (requests >= 0),
    refused bigint NOT NULL DEFAULT 0 CHECK (refused >= 0),
    input_tokens bigint NOT NULL DEFAULT 0 CHECK (input_tokens >= 0),
    output_tokens bigint NOT NULL DEFAULT 0 CHECK (output_tokens >= 0),
    updated_at timestamptz NOT NULL,
    PRIMARY KEY (day, user_id, source, model, lab_id)
);

CREATE INDEX gateway_usage_daily_user_idx ON gateway_usage_daily (user_id, day);

INSERT INTO gateway_usage_daily (day, user_id, source, model, lab_id, requests, refused, input_tokens, output_tokens, updated_at)
SELECT (created_at AT TIME ZONE 'Asia/Kolkata')::date, user_id, source, model, coalesce(lab_id, ''),
       count(*), count(*) FILTER (WHERE outcome = 'refused'),
       coalesce(sum(prompt_tokens) FILTER (WHERE outcome <> 'refused'), 0),
       coalesce(sum(completion_tokens) FILTER (WHERE outcome <> 'refused'), 0),
       now()
FROM gateway_usage
GROUP BY 1, 2, 3, 4, 5;

CREATE TABLE gateway_budgets (
    id uuid PRIMARY KEY,
    scope gateway_budget_scope NOT NULL,
    role text CHECK (role IN ('admin', 'faculty', 'researcher', 'student')),
    batch_id uuid REFERENCES people_cohorts (id) ON DELETE CASCADE,
    user_id uuid,
    period gateway_budget_period NOT NULL,
    measure gateway_budget_measure NOT NULL,
    limit_tokens bigint CHECK (limit_tokens > 0),
    warn_percent smallint NOT NULL CHECK (warn_percent BETWEEN 1 AND 99),
    reason text NOT NULL DEFAULT '',
    changed_by uuid NOT NULL,
    created_at timestamptz NOT NULL,
    updated_at timestamptz NOT NULL,
    CHECK ((scope = 'role') = (role IS NOT NULL)),
    CHECK ((scope = 'batch') = (batch_id IS NOT NULL)),
    CHECK ((scope = 'person') = (user_id IS NOT NULL)),
    CHECK (scope <> 'person' OR reason <> ''),
    UNIQUE NULLS NOT DISTINCT (scope, role, batch_id, user_id, period)
);

CREATE TABLE gateway_budget_spend (
    user_id uuid NOT NULL,
    period gateway_budget_period NOT NULL,
    starts_on date NOT NULL,
    input_tokens bigint NOT NULL DEFAULT 0 CHECK (input_tokens >= 0),
    output_tokens bigint NOT NULL DEFAULT 0 CHECK (output_tokens >= 0),
    reserved_input bigint NOT NULL DEFAULT 0 CHECK (reserved_input >= 0),
    reserved_output bigint NOT NULL DEFAULT 0 CHECK (reserved_output >= 0),
    top_up_tokens bigint NOT NULL DEFAULT 0 CHECK (top_up_tokens >= 0),
    lifted boolean NOT NULL DEFAULT false,
    warned_at timestamptz,
    updated_at timestamptz NOT NULL,
    PRIMARY KEY (user_id, period, starts_on)
);

CREATE TABLE gateway_budget_changes (
    id uuid PRIMARY KEY,
    action text NOT NULL CHECK (action IN ('set', 'removed', 'top_up', 'lifted')),
    target jsonb NOT NULL,
    before jsonb,
    after jsonb,
    reason text NOT NULL DEFAULT '',
    changed_by uuid NOT NULL,
    changed_at timestamptz NOT NULL
);

CREATE INDEX gateway_budget_changes_at_idx ON gateway_budget_changes (changed_at);

CREATE VIEW gateway_people AS
SELECT users.id AS user_id,
       users.display_name,
       coalesce(
           (SELECT roles.key FROM role_assignments
              JOIN roles ON roles.id = role_assignments.role_id
             WHERE role_assignments.user_id = users.id
               AND role_assignments.scope = 'global'
               AND (role_assignments.expires_at IS NULL OR role_assignments.expires_at > now())
               AND roles.key IN ('admin', 'faculty', 'researcher', 'student')
             ORDER BY array_position(ARRAY['admin', 'faculty', 'researcher', 'student'], roles.key)
             LIMIT 1),
           'student') AS role
FROM users;

CREATE VIEW gateway_batches AS
SELECT people_cohorts.id, people_cohorts.name
FROM people_cohorts;

CREATE VIEW gateway_people_batches AS
SELECT users.id AS user_id, people_cohorts.id AS batch_id, people_cohorts.name AS batch_name
FROM users
JOIN people_enrolments ON lower(people_enrolments.email) = lower(users.email)
JOIN people_cohorts ON people_cohorts.id = people_enrolments.cohort_id;

INSERT INTO role_permissions (role_id, permission)
SELECT id, 'gateway.view_own_usage' FROM roles WHERE key IN ('admin', 'faculty', 'researcher', 'student')
ON CONFLICT DO NOTHING;

INSERT INTO role_permissions (role_id, permission)
SELECT id, 'gateway.view_batch_usage' FROM roles WHERE key = 'batch_teacher'
ON CONFLICT DO NOTHING;

INSERT INTO notifications_templates (id, topic, subject, body, created_at, updated_at)
VALUES
    (gen_random_uuid(), 'gateway.budget_warning', 'You have used {{percent}} of your {{period}} AI token budget',
     'You have used {{used}} of your {{limit}} {{measure}} tokens for this {{period}}. The budget resets {{resets}}. Open My usage in REVA AI Studio to see where they went.', now(), now())
ON CONFLICT (topic) DO NOTHING;
