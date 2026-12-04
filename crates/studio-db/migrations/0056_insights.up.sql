INSERT INTO roles (id, key, name, description, scope, builtin) VALUES
    (gen_random_uuid(), 'management', 'Management',
     'Reads platform insights: usage, trends and weekly summaries, with people shown by pseudonym.', 'global', true);

INSERT INTO role_permissions (role_id, permission)
SELECT roles.id, granted.permission
FROM (VALUES
    ('management', 'shell.navigate'),
    ('management', 'insights.view'),
    ('admin', 'insights.view'),
    ('admin', 'insights.view_people')
) AS granted (role_key, permission)
JOIN roles ON roles.key = granted.role_key
ON CONFLICT DO NOTHING;

CREATE TABLE insights_people (
    user_id uuid PRIMARY KEY,
    pseudonym text NOT NULL UNIQUE,
    display_name text NOT NULL,
    email text,
    role text NOT NULL,
    departments text,
    cohorts text,
    joined_on date NOT NULL
);

CREATE TABLE insights_memberships (
    user_id uuid NOT NULL,
    cohort_id uuid NOT NULL,
    cohort text NOT NULL,
    department text,
    relation text NOT NULL CHECK (relation IN ('student', 'faculty')),
    PRIMARY KEY (user_id, cohort_id, relation)
);

CREATE INDEX insights_memberships_cohort_idx ON insights_memberships (cohort_id);

CREATE TABLE insights_labs (
    lab_id uuid PRIMARY KEY,
    title text NOT NULL
);

CREATE TABLE insights_daily (
    day date NOT NULL,
    user_id uuid NOT NULL,
    requests bigint NOT NULL DEFAULT 0,
    chat_turns bigint NOT NULL DEFAULT 0,
    signins bigint NOT NULL DEFAULT 0,
    lab_starts bigint NOT NULL DEFAULT 0,
    lab_completions bigint NOT NULL DEFAULT 0,
    task_minutes double precision NOT NULL DEFAULT 0,
    graded bigint NOT NULL DEFAULT 0,
    points_earned bigint NOT NULL DEFAULT 0,
    points_possible bigint NOT NULL DEFAULT 0,
    gpu_hours double precision NOT NULL DEFAULT 0,
    bookings bigint NOT NULL DEFAULT 0,
    finetune_runs bigint NOT NULL DEFAULT 0,
    finetune_succeeded bigint NOT NULL DEFAULT 0,
    finetune_failed bigint NOT NULL DEFAULT 0,
    datasets bigint NOT NULL DEFAULT 0,
    labs_authored bigint NOT NULL DEFAULT 0,
    lab_edits bigint NOT NULL DEFAULT 0,
    assignments bigint NOT NULL DEFAULT 0,
    class_slots bigint NOT NULL DEFAULT 0,
    class_hours double precision NOT NULL DEFAULT 0,
    PRIMARY KEY (day, user_id)
);

CREATE INDEX insights_daily_user_idx ON insights_daily (user_id, day);

CREATE TABLE insights_lab_daily (
    day date NOT NULL,
    user_id uuid NOT NULL,
    lab_id uuid NOT NULL,
    starts bigint NOT NULL DEFAULT 0,
    completions bigint NOT NULL DEFAULT 0,
    task_minutes double precision NOT NULL DEFAULT 0,
    graded bigint NOT NULL DEFAULT 0,
    points_earned bigint NOT NULL DEFAULT 0,
    points_possible bigint NOT NULL DEFAULT 0,
    PRIMARY KEY (day, user_id, lab_id)
);

CREATE TABLE insights_ai_daily (
    day date NOT NULL,
    user_id uuid NOT NULL,
    origin text NOT NULL,
    model text NOT NULL,
    source text NOT NULL,
    requests bigint NOT NULL,
    errors bigint NOT NULL,
    input_tokens bigint NOT NULL,
    output_tokens bigint NOT NULL,
    latency bigint[] NOT NULL,
    hours bigint[] NOT NULL CHECK (cardinality(hours) = 24),
    PRIMARY KEY (day, user_id, origin, model, source)
);

CREATE TABLE insights_attachments_daily (
    day date NOT NULL,
    user_id uuid NOT NULL,
    kind text NOT NULL,
    attachments bigint NOT NULL,
    PRIMARY KEY (day, user_id, kind)
);

CREATE TABLE insights_refreshes (
    only_row boolean PRIMARY KEY DEFAULT true CHECK (only_row),
    refreshed_at timestamptz NOT NULL,
    since date NOT NULL
);

CREATE FUNCTION insights_src_people()
RETURNS TABLE (user_id uuid, display_name text, email text, role text, joined_at timestamptz)
LANGUAGE plpgsql STABLE AS $$
#variable_conflict use_column
BEGIN
    RETURN QUERY
    SELECT users.id, users.display_name, users.email,
           coalesce(
               (SELECT roles.key FROM role_assignments
                  JOIN roles ON roles.id = role_assignments.role_id
                 WHERE role_assignments.user_id = users.id
                   AND role_assignments.scope = 'global'
                   AND (role_assignments.expires_at IS NULL OR role_assignments.expires_at > now())
                   AND roles.key IN ('admin', 'management', 'faculty', 'researcher', 'student')
                 ORDER BY array_position(ARRAY['admin', 'management', 'faculty', 'researcher', 'student'], roles.key)
                 LIMIT 1),
               'student')::text,
           users.created_at
    FROM users;
END $$;

CREATE FUNCTION insights_src_memberships()
RETURNS TABLE (user_id uuid, cohort_id uuid, cohort text, department text, relation text)
LANGUAGE plpgsql STABLE AS $$
#variable_conflict use_column
BEGIN
    RETURN QUERY
    SELECT DISTINCT users.id, people_cohorts.id, people_cohorts.name, people_cohorts.programme, 'student'::text
    FROM people_enrolments
    JOIN people_cohorts ON people_cohorts.id = people_enrolments.cohort_id
    JOIN users ON lower(users.email) = lower(people_enrolments.email)
    UNION
    SELECT role_assignments.user_id, people_cohorts.id, people_cohorts.name, people_cohorts.programme, 'faculty'::text
    FROM role_assignments
    JOIN roles ON roles.id = role_assignments.role_id
    JOIN people_cohorts ON people_cohorts.id = role_assignments.scope_id
    WHERE role_assignments.scope = 'batch'
      AND roles.key IN ('batch_teacher', 'teaching_assistant')
      AND (role_assignments.expires_at IS NULL OR role_assignments.expires_at > now());
END $$;

CREATE FUNCTION insights_src_labs()
RETURNS TABLE (lab_id uuid, title text, created_by uuid, created_at timestamptz)
LANGUAGE plpgsql STABLE AS $$
#variable_conflict use_column
BEGIN
    RETURN QUERY SELECT labs_labs.id, labs_labs.title, labs_labs.created_by, labs_labs.created_at FROM labs_labs;
END $$;

CREATE FUNCTION insights_src_signins(since timestamptz)
RETURNS TABLE (user_id uuid, at timestamptz)
LANGUAGE plpgsql STABLE AS $$
#variable_conflict use_column
BEGIN
    RETURN QUERY SELECT sessions.user_id, sessions.created_at FROM sessions WHERE sessions.created_at >= since;
END $$;

CREATE FUNCTION insights_src_requests(since timestamptz)
RETURNS TABLE (user_id uuid, model text, source text, outcome text, input_tokens bigint,
               output_tokens bigint, duration_ms integer, at timestamptz)
LANGUAGE plpgsql STABLE AS $$
#variable_conflict use_column
BEGIN
    RETURN QUERY
    SELECT gateway_usage.user_id, gateway_usage.model, gateway_usage.source::text, gateway_usage.outcome::text,
           gateway_usage.prompt_tokens::bigint, gateway_usage.completion_tokens::bigint,
           gateway_usage.duration_ms, gateway_usage.created_at
    FROM gateway_usage
    WHERE gateway_usage.created_at >= since;
END $$;

CREATE FUNCTION insights_src_lab_sessions(since timestamptz)
RETURNS TABLE (user_id uuid, lab_id uuid, started_at timestamptz, ended_at timestamptz)
LANGUAGE plpgsql STABLE AS $$
#variable_conflict use_column
BEGIN
    RETURN QUERY
    SELECT gateway_lab_tokens.user_id, labs_labs.id, gateway_lab_tokens.created_at,
           least(gateway_lab_tokens.revoked_at, gateway_lab_tokens.expires_at)
    FROM gateway_lab_tokens
    JOIN labs_labs ON lower(labs_labs.slug) = gateway_lab_tokens.lab_id
    WHERE gateway_lab_tokens.created_at >= since;
END $$;

CREATE FUNCTION insights_src_lab_completions(since timestamptz)
RETURNS TABLE (user_id uuid, lab_id uuid, at timestamptz)
LANGUAGE plpgsql STABLE AS $$
#variable_conflict use_column
BEGIN
    RETURN QUERY
    SELECT first.student_id, first.lab_id, first.created_at
    FROM (SELECT DISTINCT ON (notebooks_versions.student_id, notebooks_versions.lab_id)
                 notebooks_versions.student_id, notebooks_versions.lab_id, notebooks_versions.created_at
          FROM notebooks_versions
          WHERE notebooks_versions.kind = 'submitted'
          ORDER BY notebooks_versions.student_id, notebooks_versions.lab_id, notebooks_versions.created_at) first
    WHERE first.created_at >= since;
END $$;

CREATE FUNCTION insights_src_grades(since timestamptz)
RETURNS TABLE (user_id uuid, lab_id uuid, points_earned bigint, points_possible bigint, at timestamptz)
LANGUAGE plpgsql STABLE AS $$
#variable_conflict use_column
BEGIN
    RETURN QUERY
    SELECT grading_submissions.student_id, grading_assignments.lab_id,
           grading_submissions.points_earned::bigint, grading_submissions.points_possible::bigint,
           grading_submissions.graded_at
    FROM grading_submissions
    JOIN grading_assignments ON grading_assignments.assignment_id = grading_submissions.assignment_id
    WHERE grading_submissions.state = 'graded' AND grading_submissions.graded_at >= since;
END $$;

CREATE FUNCTION insights_src_lab_edits(since timestamptz)
RETURNS TABLE (user_id uuid, at timestamptz)
LANGUAGE plpgsql STABLE AS $$
#variable_conflict use_column
BEGIN
    RETURN QUERY
    SELECT audit_events.actor_id, audit_events.created_at
    FROM audit_events
    WHERE audit_events.plugin = 'labs' AND audit_events.method IN ('POST', 'PUT', 'PATCH', 'DELETE')
      AND audit_events.status < 400 AND audit_events.actor_id IS NOT NULL
      AND audit_events.created_at >= since;
END $$;

CREATE FUNCTION insights_src_assignments(since timestamptz)
RETURNS TABLE (user_id uuid, cohort_id uuid, at timestamptz)
LANGUAGE plpgsql STABLE AS $$
#variable_conflict use_column
BEGIN
    RETURN QUERY
    SELECT labs_assignments.published_by, labs_assignments.cohort_id, labs_assignments.created_at
    FROM labs_assignments WHERE labs_assignments.created_at >= since;
END $$;

CREATE FUNCTION insights_src_class_slots(since timestamptz)
RETURNS TABLE (user_id uuid, cohort_id uuid, starts_at timestamptz, ends_at timestamptz, at timestamptz)
LANGUAGE plpgsql STABLE AS $$
#variable_conflict use_column
BEGIN
    RETURN QUERY
    SELECT labs_class_slots.created_by, labs_class_slots.cohort_id, labs_class_slots.starts_at,
           labs_class_slots.ends_at, labs_class_slots.created_at
    FROM labs_class_slots WHERE labs_class_slots.created_at >= since;
END $$;

CREATE FUNCTION insights_src_bookings(since timestamptz)
RETURNS TABLE (user_id uuid, at timestamptz)
LANGUAGE plpgsql STABLE AS $$
#variable_conflict use_column
BEGIN
    RETURN QUERY
    SELECT booking_bookings.user_id, booking_bookings.created_at
    FROM booking_bookings WHERE booking_bookings.created_at >= since;
END $$;

CREATE FUNCTION insights_src_finetune(since timestamptz)
RETURNS TABLE (user_id uuid, base_model text, state text, at timestamptz)
LANGUAGE plpgsql STABLE AS $$
#variable_conflict use_column
BEGIN
    RETURN QUERY
    SELECT finetune_runs.owner_id, finetune_runs.base_model, finetune_runs.state::text, finetune_runs.started_at
    FROM finetune_runs WHERE finetune_runs.started_at >= since;
END $$;

CREATE FUNCTION insights_src_datasets(since timestamptz)
RETURNS TABLE (user_id uuid, at timestamptz)
LANGUAGE plpgsql STABLE AS $$
#variable_conflict use_column
BEGIN
    RETURN QUERY
    SELECT datasets_entries.owner_id, datasets_entries.created_at
    FROM datasets_entries WHERE datasets_entries.created_at >= since
    UNION ALL
    SELECT finetune_datasets.owner_id, finetune_datasets.created_at
    FROM finetune_datasets WHERE finetune_datasets.created_at >= since;
END $$;

CREATE FUNCTION insights_src_gpu_spans(since timestamptz)
RETURNS TABLE (user_id uuid, started_at timestamptz, ended_at timestamptz)
LANGUAGE plpgsql STABLE AS $$
#variable_conflict use_column
BEGIN
    RETURN QUERY
    SELECT monitoring_gpu_spans.user_id, monitoring_gpu_spans.started_at, monitoring_gpu_spans.ended_at
    FROM monitoring_gpu_spans
    WHERE monitoring_gpu_spans.started_at IS NOT NULL
      AND (monitoring_gpu_spans.ended_at IS NULL OR monitoring_gpu_spans.ended_at > since);
END $$;

CREATE FUNCTION insights_src_attachments(since timestamptz)
RETURNS TABLE (user_id uuid, kind text, at timestamptz)
LANGUAGE plpgsql STABLE AS $$
BEGIN
    IF to_regclass('public.chat_attachments') IS NULL THEN
        RETURN;
    END IF;
    RETURN QUERY EXECUTE
        'SELECT user_id, kind::text, created_at FROM chat_attachments WHERE created_at >= $1'
        USING since;
END $$;

CREATE TABLE insights_summaries (
    week date PRIMARY KEY,
    model text NOT NULL,
    summary text NOT NULL,
    figures jsonb NOT NULL,
    created_at timestamptz NOT NULL
);
