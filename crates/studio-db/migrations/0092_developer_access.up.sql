INSERT INTO role_permissions (role_id, permission)
SELECT roles.id, 'gateway.use'
FROM roles
WHERE roles.key IN ('management', 'inference_only')
ON CONFLICT DO NOTHING;

ALTER TABLE gateway_access_keys
    ADD COLUMN revoked_by uuid,
    ADD COLUMN revoke_reason text CHECK (revoke_reason IS NULL OR (revoke_reason <> '' AND length(revoke_reason) <= 300)),
    ADD COLUMN expiry_noted_at timestamptz;

CREATE INDEX gateway_access_keys_expiry_idx ON gateway_access_keys (expires_at)
    WHERE revoked_at IS NULL AND expiry_noted_at IS NULL;

CREATE TABLE gateway_key_settings (
    singleton boolean PRIMARY KEY DEFAULT true CHECK (singleton),
    default_lifetime_days integer NOT NULL DEFAULT 90 CHECK (default_lifetime_days BETWEEN 1 AND 365),
    max_lifetime_days integer NOT NULL DEFAULT 180 CHECK (max_lifetime_days BETWEEN 1 AND 365),
    keys_per_person integer NOT NULL DEFAULT 5 CHECK (keys_per_person BETWEEN 1 AND 50),
    requests_per_minute integer NOT NULL DEFAULT 60 CHECK (requests_per_minute BETWEEN 1 AND 6000),
    lab_priority boolean NOT NULL DEFAULT true,
    pause_in_restricted_labs boolean NOT NULL DEFAULT true,
    updated_by uuid,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now(),
    CHECK (default_lifetime_days <= max_lifetime_days)
);

INSERT INTO gateway_key_settings (singleton) VALUES (true);

CREATE TABLE gateway_key_role_budgets (
    role_key text PRIMARY KEY REFERENCES roles (key) ON UPDATE CASCADE ON DELETE CASCADE,
    daily_tokens bigint NOT NULL CHECK (daily_tokens BETWEEN 1000 AND 1000000000),
    updated_by uuid,
    created_at timestamptz NOT NULL DEFAULT now(),
    updated_at timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE gateway_key_usage_daily (
    access_key_id uuid NOT NULL REFERENCES gateway_access_keys (id) ON DELETE CASCADE,
    day date NOT NULL,
    requests bigint NOT NULL DEFAULT 0 CHECK (requests >= 0),
    refused bigint NOT NULL DEFAULT 0 CHECK (refused >= 0),
    input_tokens bigint NOT NULL DEFAULT 0 CHECK (input_tokens >= 0),
    output_tokens bigint NOT NULL DEFAULT 0 CHECK (output_tokens >= 0),
    updated_at timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (access_key_id, day)
);

CREATE INDEX gateway_key_usage_daily_day_idx ON gateway_key_usage_daily (day);

INSERT INTO gateway_key_usage_daily (access_key_id, day, requests, refused, input_tokens, output_tokens, updated_at)
SELECT gateway_usage.access_key_id,
       (gateway_usage.created_at AT TIME ZONE 'Asia/Kolkata')::date,
       count(*),
       count(*) FILTER (WHERE gateway_usage.outcome = 'refused'),
       coalesce(sum(gateway_usage.prompt_tokens) FILTER (
           WHERE gateway_usage.outcome IN ('completed', 'cut_short', 'cancelled')
              OR (gateway_usage.outcome = 'failed' AND gateway_usage.completion_tokens > 0)), 0),
       coalesce(sum(gateway_usage.completion_tokens) FILTER (
           WHERE gateway_usage.outcome IN ('completed', 'cut_short', 'cancelled')
              OR (gateway_usage.outcome = 'failed' AND gateway_usage.completion_tokens > 0)), 0),
       now()
FROM gateway_usage
JOIN gateway_access_keys ON gateway_access_keys.id = gateway_usage.access_key_id
GROUP BY 1, 2;

CREATE VIEW gateway_roles AS
SELECT roles.key, roles.name, roles.builtin
FROM roles
WHERE roles.scope = 'global';

CREATE VIEW gateway_key_people AS
SELECT users.id AS user_id,
       users.display_name,
       users.email,
       users.disabled_at IS NOT NULL AS disabled,
       held.key AS role_key,
       held.name AS role_name
FROM users
LEFT JOIN LATERAL (
    SELECT roles.key, roles.name
    FROM role_assignments
    JOIN roles ON roles.id = role_assignments.role_id
    WHERE role_assignments.user_id = users.id
      AND role_assignments.scope = 'global'
      AND (role_assignments.expires_at IS NULL OR role_assignments.expires_at > now())
    ORDER BY coalesce(array_position(
                 ARRAY['admin', 'faculty', 'management', 'researcher', 'student', 'inference_only'],
                 roles.key), 100),
             roles.key
    LIMIT 1
) AS held ON true;
