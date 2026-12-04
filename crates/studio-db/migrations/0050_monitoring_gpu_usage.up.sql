CREATE VIEW monitoring_gpu_spans AS
SELECT booking_bookings.user_id,
       CASE WHEN booking_aidaptiv.booking_id IS NOT NULL THEN 'aidaptiv'
            ELSE regexp_replace(booking_slices.resource, '^nvidia\.com/', '') END AS gpu,
       coalesce(booking_aidaptiv.started_at, booking_bookings.session_started_at,
                booking_bookings.checked_in_at, booking_bookings.starts_at) AS started_at,
       CASE WHEN booking_bookings.state = 'active'
            THEN coalesce(booking_aidaptiv.stopped_at, booking_bookings.ended_at)
            ELSE coalesce(booking_aidaptiv.stopped_at, booking_bookings.ended_at, booking_bookings.ends_at) END AS ended_at
FROM booking_bookings
JOIN booking_slices ON booking_slices.id = booking_bookings.slice_id
LEFT JOIN booking_aidaptiv ON booking_aidaptiv.booking_id = booking_bookings.id
WHERE booking_bookings.state IN ('active', 'completed', 'reclaimed')
UNION ALL
SELECT finetune_runs.owner_id,
       CASE WHEN finetune_runs.engine = 'aidaptiv' THEN 'aidaptiv'
            ELSE coalesce(
                (SELECT regexp_replace(resource, '^nvidia\.com/', '')
                   FROM jsonb_object_keys(finetune_runs.job_spec #> '{spec,template,spec,containers,0,resources,limits}') AS resource
                  WHERE resource LIKE 'nvidia.com/%'
                  LIMIT 1),
                'gpu') END,
       CASE WHEN finetune_runs.engine = 'aidaptiv' THEN finetune_runs.started_at
            ELSE finetune_runs.admitted_at END,
       finetune_runs.finished_at
FROM finetune_runs
WHERE finetune_runs.booking_id IS NULL
  AND (finetune_runs.engine = 'aidaptiv' OR finetune_runs.admitted_at IS NOT NULL);

CREATE VIEW monitoring_people AS
SELECT users.id AS user_id,
       users.display_name,
       users.email,
       coalesce(
           (SELECT roles.key FROM role_assignments
              JOIN roles ON roles.id = role_assignments.role_id
             WHERE role_assignments.user_id = users.id
               AND role_assignments.scope = 'global'
               AND (role_assignments.expires_at IS NULL OR role_assignments.expires_at > now())
               AND roles.key IN ('admin', 'faculty', 'researcher', 'student')
             ORDER BY array_position(ARRAY['admin', 'faculty', 'researcher', 'student'], roles.key)
             LIMIT 1),
           'student') AS role,
       (SELECT string_agg(DISTINCT people_cohorts.name, ', ')
          FROM people_enrolments
          JOIN people_cohorts ON people_cohorts.id = people_enrolments.cohort_id
         WHERE lower(people_enrolments.email) = lower(users.email)) AS batches
FROM users;

INSERT INTO role_permissions (role_id, permission)
SELECT roles.id, 'monitoring.view_usage' FROM roles WHERE roles.key = 'admin'
ON CONFLICT DO NOTHING;
