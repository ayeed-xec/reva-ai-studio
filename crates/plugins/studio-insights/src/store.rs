use serde::Serialize;
use sqlx::postgres::{PgArguments, PgRow};
use sqlx::query::QueryAs;
use sqlx::{FromRow, PgPool, Postgres};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use crate::filter::Filter;

pub(crate) const STUDIO: &str = "studio";
pub(crate) const LATENCY_BOUNDS_MS: [u32; 12] = [
    250, 500, 1_000, 2_000, 3_000, 5_000, 8_000, 12_000, 20_000, 30_000, 60_000, 120_000,
];

const SINCE: &str = concat!(
    "($1::date::timestamp AT TIME ZONE '",
    studio_plugin::studio_time_zone!(),
    "')"
);

const ROLE: &str = "($3::text IS NULL OR p.role = $3)";

const GROUPS: &str = "($4::uuid IS NULL OR EXISTS (SELECT 1 FROM insights_memberships m
                          WHERE m.user_id = p.user_id AND m.cohort_id = $4))
     AND ($5::text IS NULL OR EXISTS (SELECT 1 FROM insights_memberships m
                          WHERE m.user_id = p.user_id AND m.department = $5))";

const MODEL: &str = "a.origin = $7 AND ($6::text IS NULL OR a.model = $6)";

const DAILY_METRICS: [(&str, bool); 20] = [
    ("requests", false),
    ("chat_turns", false),
    ("signins", false),
    ("lab_starts", false),
    ("lab_completions", false),
    ("task_minutes", true),
    ("graded", false),
    ("points_earned", false),
    ("points_possible", false),
    ("gpu_hours", true),
    ("bookings", false),
    ("finetune_runs", false),
    ("finetune_succeeded", false),
    ("finetune_failed", false),
    ("datasets", false),
    ("labs_authored", false),
    ("lab_edits", false),
    ("assignments", false),
    ("class_slots", false),
    ("class_hours", true),
];

fn local_day(column: &str) -> String {
    format!(
        concat!(
            "({} AT TIME ZONE '",
            studio_plugin::studio_time_zone!(),
            "')::date"
        ),
        column
    )
}

fn people() -> String {
    format!("{ROLE} AND {GROUPS}")
}

fn filtered<'q, O>(sql: &'q str, filter: &'q Filter) -> QueryAs<'q, Postgres, O, PgArguments>
where
    O: for<'r> FromRow<'r, PgRow>,
{
    sqlx::query_as::<_, O>(sql)
        .bind(filter.from)
        .bind(filter.to)
        .bind(filter.role.as_deref())
        .bind(filter.cohort)
        .bind(filter.department.as_deref())
        .bind(filter.model.as_deref())
        .bind(STUDIO)
}

fn ai_rows_sql() -> String {
    let at = concat!(
        "r.at AT TIME ZONE '",
        studio_plugin::studio_time_zone!(),
        "'"
    );
    let bounds = LATENCY_BOUNDS_MS.map(|bound| bound.to_string()).join(", ");
    let latency = (0..=LATENCY_BOUNDS_MS.len())
        .map(|bucket| {
            format!(
                "count(*) FILTER (WHERE width_bucket(r.duration_ms, ARRAY[{bounds}]) = {bucket})"
            )
        })
        .collect::<Vec<_>>()
        .join(", ");
    let hours = (0..24)
        .map(|hour| format!("count(*) FILTER (WHERE date_part('hour', {at}) = {hour})"))
        .collect::<Vec<_>>()
        .join(", ");
    format!(
        "INSERT INTO insights_ai_daily (day, user_id, origin, model, source, requests, errors,
                                        input_tokens, output_tokens, latency, hours)
         SELECT ({at})::date, r.user_id, $2, r.model, r.source, count(*),
                count(*) FILTER (WHERE r.outcome = 'failed'),
                coalesce(sum(r.input_tokens), 0)::bigint, coalesce(sum(r.output_tokens), 0)::bigint,
                ARRAY[{latency}], ARRAY[{hours}]
         FROM insights_src_requests({SINCE}) r
         GROUP BY 1, 2, 3, 4, 5"
    )
}

fn lab_rows_sql() -> String {
    let started = local_day("s.started_at");
    let completed = local_day("c.at");
    let graded = local_day("g.at");
    format!(
        "INSERT INTO insights_lab_daily (day, user_id, lab_id, starts, completions, task_minutes,
                                         graded, points_earned, points_possible)
         SELECT day, user_id, lab_id, sum(starts)::bigint, sum(completions)::bigint,
                sum(task_minutes)::float8, sum(graded)::bigint, sum(points_earned)::bigint,
                sum(points_possible)::bigint
         FROM (
             SELECT {started} AS day, s.user_id, s.lab_id, 1 AS starts, 0 AS completions,
                    greatest(0, date_part('epoch', least(coalesce(s.ended_at, $2), $2,
                        s.started_at + interval '8 hours') - s.started_at) / 60)::float8 AS task_minutes,
                    0 AS graded, 0::bigint AS points_earned, 0::bigint AS points_possible
             FROM insights_src_lab_sessions({SINCE}) s
             UNION ALL
             SELECT {completed}, c.user_id, c.lab_id, 0, 1, 0, 0, 0, 0
             FROM insights_src_lab_completions({SINCE}) c
             UNION ALL
             SELECT {graded}, g.user_id, g.lab_id, 0, 0, 0, 1, g.points_earned, g.points_possible
             FROM insights_src_grades({SINCE}) g
         ) insights_lab_facts
         GROUP BY day, user_id, lab_id"
    )
}

fn daily_rows_sql() -> String {
    let columns = DAILY_METRICS.map(|(name, _)| name).join(", ");
    let pivot = DAILY_METRICS
        .map(|(name, float)| {
            let kind = if float { "float8" } else { "bigint" };
            format!("coalesce(sum(amount) FILTER (WHERE metric = '{name}'), 0)::{kind}")
        })
        .join(", ");
    let insights_facts = [
        "SELECT a.day, a.user_id, v.metric, v.amount FROM insights_ai_daily a
         CROSS JOIN LATERAL (VALUES ('requests', a.requests::float8),
             ('chat_turns', CASE WHEN a.source = 'chat' THEN a.requests ELSE 0 END::float8)) v (metric, amount)
         WHERE a.day >= $1 AND a.origin = 'studio'"
            .to_owned(),
        "SELECT l.day, l.user_id, v.metric, v.amount FROM insights_lab_daily l
         CROSS JOIN LATERAL (VALUES ('lab_starts', l.starts::float8),
             ('lab_completions', l.completions::float8), ('task_minutes', l.task_minutes),
             ('graded', l.graded::float8), ('points_earned', l.points_earned::float8),
             ('points_possible', l.points_possible::float8)) v (metric, amount)
         WHERE l.day >= $1"
            .to_owned(),
        format!(
            "SELECT {}, x.user_id, 'signins', 1 FROM insights_src_signins({SINCE}) x",
            local_day("x.at")
        ),
        format!(
            "SELECT {}, x.user_id, 'bookings', 1 FROM insights_src_bookings({SINCE}) x",
            local_day("x.at")
        ),
        format!(
            "SELECT {}, x.user_id, 'datasets', 1 FROM insights_src_datasets({SINCE}) x",
            local_day("x.at")
        ),
        format!(
            "SELECT {}, x.user_id, 'lab_edits', 1 FROM insights_src_lab_edits({SINCE}) x",
            local_day("x.at")
        ),
        format!(
            "SELECT {}, x.user_id, 'assignments', 1 FROM insights_src_assignments({SINCE}) x",
            local_day("x.at")
        ),
        format!(
            "SELECT {}, x.created_by, 'labs_authored', 1 FROM insights_src_labs() x
             WHERE x.created_at >= {SINCE}",
            local_day("x.created_at")
        ),
        format!(
            "SELECT {}, x.user_id, v.metric, v.amount FROM insights_src_finetune({SINCE}) x
             CROSS JOIN LATERAL (VALUES ('finetune_runs', 1::float8),
                 ('finetune_succeeded', CASE WHEN x.state = 'succeeded' THEN 1 ELSE 0 END::float8),
                 ('finetune_failed', CASE WHEN x.state = 'failed' THEN 1 ELSE 0 END::float8)) v (metric, amount)",
            local_day("x.at")
        ),
        format!(
            "SELECT {}, x.user_id, v.metric, v.amount FROM insights_src_class_slots({SINCE}) x
             CROSS JOIN LATERAL (VALUES ('class_slots', 1::float8),
                 ('class_hours', date_part('epoch', x.ends_at - x.starts_at) / 3600)) v (metric, amount)",
            local_day("x.at")
        ),
        format!(
            concat!("SELECT d.day, s.user_id, 'gpu_hours',
                    date_part('epoch', least(coalesce(s.ended_at, $2), d.closes)
                                       - greatest(s.started_at, d.opens)) / 3600
             FROM insights_src_gpu_spans({SINCE}) s
             JOIN (SELECT local::date AS day,
                          local AT TIME ZONE '", studio_plugin::studio_time_zone!(), "' AS opens,
                          (local + interval '1 day') AT TIME ZONE '", studio_plugin::studio_time_zone!(), "' AS closes
                   FROM generate_series($1::date::timestamp, {}::timestamp, interval '1 day') AS local) d
               ON s.started_at < d.closes AND coalesce(s.ended_at, $2) > d.opens
             WHERE least(coalesce(s.ended_at, $2), d.closes) > greatest(s.started_at, d.opens)"),
            local_day("$2"),
            SINCE = SINCE
        ),
    ]
    .join("\n UNION ALL\n ");
    format!(
        "INSERT INTO insights_daily (day, user_id, {columns})
         SELECT day, user_id, {pivot}
         FROM ({insights_facts}) insights_facts
         WHERE day >= $1
         GROUP BY day, user_id"
    )
}

pub(crate) async fn refresh(
    pool: &PgPool,
    since: Date,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    let mut transaction = pool.begin().await?;
    sqlx::query("DELETE FROM insights_memberships")
        .execute(&mut *transaction)
        .await?;
    sqlx::query(
        "INSERT INTO insights_memberships (user_id, cohort_id, cohort, department, relation)
         SELECT user_id, cohort_id, cohort, department, relation FROM insights_src_memberships()",
    )
    .execute(&mut *transaction)
    .await?;
    sqlx::query(&format!(
        "INSERT INTO insights_people (user_id, pseudonym, display_name, email, role, departments,
                                      cohorts, joined_on)
         SELECT s.user_id, 'P-' || upper(substr(md5(random()::text || s.user_id::text), 1, 10)),
                s.display_name, s.email, s.role,
                (SELECT string_agg(DISTINCT m.department, ', ') FROM insights_memberships m
                  WHERE m.user_id = s.user_id),
                (SELECT string_agg(DISTINCT m.cohort, ', ') FROM insights_memberships m
                  WHERE m.user_id = s.user_id),
                {}
         FROM insights_src_people() s
         ON CONFLICT (user_id) DO UPDATE SET display_name = EXCLUDED.display_name,
             email = EXCLUDED.email, role = EXCLUDED.role, departments = EXCLUDED.departments,
             cohorts = EXCLUDED.cohorts, joined_on = EXCLUDED.joined_on",
        local_day("s.joined_at")
    ))
    .execute(&mut *transaction)
    .await?;
    sqlx::query(
        "INSERT INTO insights_labs (lab_id, title) SELECT lab_id, title FROM insights_src_labs()
         ON CONFLICT (lab_id) DO UPDATE SET title = EXCLUDED.title",
    )
    .execute(&mut *transaction)
    .await?;
    sqlx::query("DELETE FROM insights_ai_daily WHERE day >= $1 AND origin = $2")
        .bind(since)
        .bind(STUDIO)
        .execute(&mut *transaction)
        .await?;
    sqlx::query(&ai_rows_sql())
        .bind(since)
        .bind(STUDIO)
        .execute(&mut *transaction)
        .await?;
    sqlx::query("DELETE FROM insights_attachments_daily WHERE day >= $1")
        .bind(since)
        .execute(&mut *transaction)
        .await?;
    sqlx::query(&format!(
        "INSERT INTO insights_attachments_daily (day, user_id, kind, attachments)
         SELECT {}, x.user_id, x.kind, count(*) FROM insights_src_attachments({SINCE}) x
         GROUP BY 1, 2, 3",
        local_day("x.at")
    ))
    .bind(since)
    .execute(&mut *transaction)
    .await?;
    for statement in [
        "DELETE FROM insights_lab_daily WHERE day >= $1".to_owned(),
        lab_rows_sql(),
        "DELETE FROM insights_daily WHERE day >= $1".to_owned(),
        daily_rows_sql(),
    ] {
        sqlx::query(&statement)
            .bind(since)
            .bind(now)
            .execute(&mut *transaction)
            .await?;
    }
    sqlx::query(
        "INSERT INTO insights_refreshes (only_row, refreshed_at, since) VALUES (true, $1, $2)
         ON CONFLICT (only_row) DO UPDATE SET refreshed_at = $1, since = $2",
    )
    .bind(now)
    .bind(since)
    .execute(&mut *transaction)
    .await?;
    transaction.commit().await
}

pub(crate) async fn refreshed_at(pool: &PgPool) -> Result<Option<OffsetDateTime>, sqlx::Error> {
    sqlx::query_scalar("SELECT refreshed_at FROM insights_refreshes")
        .fetch_optional(pool)
        .await
}

#[derive(FromRow, Serialize)]
pub(crate) struct Cohort {
    pub(crate) id: Uuid,
    pub(crate) name: String,
    pub(crate) department: Option<String>,
}

pub(crate) async fn cohorts(pool: &PgPool) -> Result<Vec<Cohort>, sqlx::Error> {
    sqlx::query_as(
        "SELECT DISTINCT cohort_id AS id, cohort AS name, department FROM insights_memberships
         ORDER BY name",
    )
    .fetch_all(pool)
    .await
}

pub(crate) async fn departments(pool: &PgPool) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT DISTINCT department FROM insights_memberships WHERE department IS NOT NULL
         ORDER BY department",
    )
    .fetch_all(pool)
    .await
}

pub(crate) async fn models(pool: &PgPool) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar("SELECT DISTINCT model FROM insights_ai_daily ORDER BY model")
        .fetch_all(pool)
        .await
}

#[derive(FromRow, Serialize)]
pub(crate) struct Totals {
    pub(crate) active_users: i64,
    pub(crate) new_users: i64,
    pub(crate) sessions: i64,
    pub(crate) gpu_hours: f64,
    pub(crate) chat_turns: i64,
    pub(crate) requests: i64,
}

pub(crate) async fn totals(pool: &PgPool, filter: &Filter) -> Result<Totals, sqlx::Error> {
    let people = people();
    let sql = format!(
        "SELECT count(DISTINCT a.user_id) AS active_users,
                coalesce(sum(a.signins), 0)::bigint AS sessions,
                coalesce(sum(a.gpu_hours), 0)::float8 AS gpu_hours,
                coalesce(sum(a.chat_turns), 0)::bigint AS chat_turns,
                coalesce(sum(a.requests), 0)::bigint AS requests,
                (SELECT count(*) FROM insights_people p
                  WHERE p.joined_on BETWEEN $1 AND $2 AND {people}) AS new_users
         FROM insights_daily a JOIN insights_people p ON p.user_id = a.user_id
         WHERE a.day BETWEEN $1 AND $2 AND {people}"
    );
    filtered(&sql, filter).fetch_one(pool).await
}

#[derive(FromRow, Serialize)]
pub(crate) struct DayPoint {
    pub(crate) day: String,
    pub(crate) active: i64,
    pub(crate) weekly_active: i64,
    pub(crate) monthly_active: i64,
    pub(crate) new_users: i64,
    pub(crate) sessions: i64,
    pub(crate) gpu_hours: f64,
}

pub(crate) async fn series(pool: &PgPool, filter: &Filter) -> Result<Vec<DayPoint>, sqlx::Error> {
    let people = people();
    let sql = format!(
        "WITH insights_active AS (
             SELECT a.day, a.user_id, a.signins, a.gpu_hours
             FROM insights_daily a JOIN insights_people p ON p.user_id = a.user_id
             WHERE a.day BETWEEN $1::date - 29 AND $2 AND {people}
         )
         SELECT to_char(d.day, 'YYYY-MM-DD') AS day,
                (SELECT count(DISTINCT x.user_id) FROM insights_active x WHERE x.day = d.day) AS active,
                (SELECT count(DISTINCT x.user_id) FROM insights_active x
                  WHERE x.day BETWEEN d.day - 6 AND d.day) AS weekly_active,
                (SELECT count(DISTINCT x.user_id) FROM insights_active x
                  WHERE x.day BETWEEN d.day - 29 AND d.day) AS monthly_active,
                (SELECT count(*) FROM insights_people p WHERE p.joined_on = d.day AND {people}) AS new_users,
                (SELECT coalesce(sum(x.signins), 0)::bigint FROM insights_active x WHERE x.day = d.day) AS sessions,
                (SELECT coalesce(sum(x.gpu_hours), 0)::float8 FROM insights_active x WHERE x.day = d.day) AS gpu_hours
         FROM (SELECT local::date AS day
               FROM generate_series($1::date::timestamp, $2::date::timestamp, interval '1 day') AS local) d
         ORDER BY d.day"
    );
    filtered(&sql, filter).fetch_all(pool).await
}

#[derive(FromRow, Serialize)]
pub(crate) struct WeekRetention {
    pub(crate) week: String,
    pub(crate) active: i64,
    pub(crate) returning: i64,
    pub(crate) previous: i64,
}

pub(crate) async fn retention(
    pool: &PgPool,
    filter: &Filter,
) -> Result<Vec<WeekRetention>, sqlx::Error> {
    let people = people();
    let sql = format!(
        "WITH insights_weeks AS (
             SELECT DISTINCT date_trunc('week', a.day)::date AS week, a.user_id
             FROM insights_daily a JOIN insights_people p ON p.user_id = a.user_id
             WHERE a.day BETWEEN date_trunc('week', $1::date)::date - 7 AND $2 AND {people}
         )
         SELECT to_char(w.week, 'YYYY-MM-DD') AS week, count(*) AS active,
                count(earlier.user_id) AS returning,
                (SELECT count(*) FROM insights_weeks q WHERE q.week = w.week - 7) AS previous
         FROM insights_weeks w
         LEFT JOIN insights_weeks earlier ON earlier.user_id = w.user_id AND earlier.week = w.week - 7
         WHERE w.week >= date_trunc('week', $1::date)::date
         GROUP BY w.week ORDER BY w.week"
    );
    filtered(&sql, filter).fetch_all(pool).await
}

#[derive(FromRow)]
pub(crate) struct PersonRow {
    pub(crate) pseudonym: String,
    pub(crate) display_name: String,
    pub(crate) email: Option<String>,
    pub(crate) role: String,
    pub(crate) departments: Option<String>,
    pub(crate) cohorts: Option<String>,
}

#[derive(FromRow)]
pub(crate) struct TopRow {
    #[sqlx(flatten)]
    pub(crate) person: PersonRow,
    pub(crate) chat_turns: i64,
    pub(crate) tokens: i64,
    pub(crate) gpu_hours: f64,
    pub(crate) labs_completed: i64,
    pub(crate) finetune_runs: i64,
}

pub(crate) async fn top_users(
    pool: &PgPool,
    filter: &Filter,
    by: &str,
    limit: i64,
) -> Result<Vec<TopRow>, sqlx::Error> {
    let people = people();
    let sql = format!(
        "WITH insights_ai AS (
             SELECT a.user_id, coalesce(sum(a.requests) FILTER (WHERE a.source = 'chat'), 0)::bigint AS chat_turns,
                    coalesce(sum(a.input_tokens + a.output_tokens), 0)::bigint AS tokens
             FROM insights_ai_daily a
             WHERE a.day BETWEEN $1 AND $2 AND {MODEL}
             GROUP BY a.user_id
         ),
         insights_rest AS (
             SELECT r.user_id, sum(r.gpu_hours)::float8 AS gpu_hours,
                    sum(r.lab_completions)::bigint AS labs_completed,
                    sum(r.finetune_runs)::bigint AS finetune_runs
             FROM insights_daily r WHERE r.day BETWEEN $1 AND $2
             GROUP BY r.user_id
         )
         SELECT p.pseudonym, p.display_name, p.email, p.role, p.departments, p.cohorts,
                coalesce(ai.chat_turns, 0) AS chat_turns, coalesce(ai.tokens, 0) AS tokens,
                coalesce(rest.gpu_hours, 0) AS gpu_hours,
                coalesce(rest.labs_completed, 0) AS labs_completed,
                coalesce(rest.finetune_runs, 0) AS finetune_runs
         FROM insights_people p
         LEFT JOIN insights_ai ai ON ai.user_id = p.user_id
         LEFT JOIN insights_rest rest ON rest.user_id = p.user_id
         WHERE {people} AND coalesce({by}, 0) > 0
         ORDER BY {by} DESC, p.pseudonym
         LIMIT $8"
    );
    filtered(&sql, filter).bind(limit).fetch_all(pool).await
}

#[derive(FromRow, Serialize)]
pub(crate) struct LabTotals {
    pub(crate) starts: i64,
    pub(crate) completions: i64,
    pub(crate) students_started: i64,
    pub(crate) students_completed: i64,
    pub(crate) task_minutes: f64,
}

pub(crate) async fn lab_totals(pool: &PgPool, filter: &Filter) -> Result<LabTotals, sqlx::Error> {
    let people = people();
    let sql = format!(
        "SELECT coalesce(sum(l.starts), 0)::bigint AS starts,
                coalesce(sum(l.completions), 0)::bigint AS completions,
                count(DISTINCT l.user_id) FILTER (WHERE l.starts > 0) AS students_started,
                count(DISTINCT l.user_id) FILTER (WHERE l.completions > 0) AS students_completed,
                coalesce(sum(l.task_minutes), 0)::float8 AS task_minutes
         FROM insights_lab_daily l JOIN insights_people p ON p.user_id = l.user_id
         WHERE l.day BETWEEN $1 AND $2 AND {people}"
    );
    filtered(&sql, filter).fetch_one(pool).await
}

#[derive(FromRow, Serialize)]
pub(crate) struct LabUse {
    pub(crate) lab_id: Uuid,
    pub(crate) title: String,
    pub(crate) starts: i64,
    pub(crate) completions: i64,
    pub(crate) task_minutes: f64,
    pub(crate) students: i64,
    pub(crate) abandoned: i64,
}

pub(crate) async fn labs(pool: &PgPool, filter: &Filter) -> Result<Vec<LabUse>, sqlx::Error> {
    let people = people();
    let sql = format!(
        "WITH insights_scope AS (
             SELECT l.* FROM insights_lab_daily l JOIN insights_people p ON p.user_id = l.user_id
             WHERE l.day <= $2 AND {people}
         ),
         insights_started AS (
             SELECT s.lab_id, s.user_id FROM insights_scope s
             WHERE s.day >= $1 AND s.starts > 0 GROUP BY s.lab_id, s.user_id
         ),
         insights_done AS (
             SELECT s.lab_id, s.user_id FROM insights_scope s
             WHERE s.completions > 0 GROUP BY s.lab_id, s.user_id
         ),
         insights_amounts AS (
             SELECT s.lab_id, sum(s.starts)::bigint AS starts, sum(s.completions)::bigint AS completions,
                    sum(s.task_minutes)::float8 AS task_minutes
             FROM insights_scope s WHERE s.day >= $1 GROUP BY s.lab_id
         )
         SELECT a.lab_id, coalesce(t.title, 'Removed lab') AS title, a.starts, a.completions,
                a.task_minutes,
                (SELECT count(*) FROM insights_started s WHERE s.lab_id = a.lab_id) AS students,
                (SELECT count(*) FROM insights_started s
                  WHERE s.lab_id = a.lab_id
                    AND NOT EXISTS (SELECT 1 FROM insights_done d
                                     WHERE d.lab_id = s.lab_id AND d.user_id = s.user_id)) AS abandoned
         FROM insights_amounts a LEFT JOIN insights_labs t ON t.lab_id = a.lab_id
         ORDER BY a.starts DESC, title
         LIMIT 100"
    );
    filtered(&sql, filter).fetch_all(pool).await
}

#[derive(FromRow, Serialize)]
pub(crate) struct SubjectChat {
    pub(crate) department: String,
    pub(crate) chat_turns: i64,
    pub(crate) people: i64,
}

pub(crate) async fn chat_by_department(
    pool: &PgPool,
    filter: &Filter,
) -> Result<Vec<SubjectChat>, sqlx::Error> {
    let people = people();
    let sql = format!(
        "SELECT coalesce(m.department, 'No programme') AS department,
                sum(a.requests)::bigint AS chat_turns, count(DISTINCT a.user_id) AS people
         FROM insights_ai_daily a
         JOIN insights_people p ON p.user_id = a.user_id
         LEFT JOIN (SELECT DISTINCT user_id, department FROM insights_memberships) m
           ON m.user_id = a.user_id
         WHERE a.day BETWEEN $1 AND $2 AND a.source = 'chat' AND {MODEL} AND {people}
         GROUP BY 1 ORDER BY chat_turns DESC, department"
    );
    filtered(&sql, filter).fetch_all(pool).await
}

#[derive(FromRow, Serialize)]
pub(crate) struct Teaching {
    pub(crate) tutor_turns: i64,
    pub(crate) chat_turns: i64,
    pub(crate) students_chatting: i64,
}

pub(crate) async fn teaching(pool: &PgPool, filter: &Filter) -> Result<Teaching, sqlx::Error> {
    let sql = format!(
        "SELECT coalesce(sum(a.requests) FILTER (WHERE p.role = 'student'), 0)::bigint AS tutor_turns,
                coalesce(sum(a.requests), 0)::bigint AS chat_turns,
                count(DISTINCT a.user_id) FILTER (WHERE p.role = 'student') AS students_chatting
         FROM insights_ai_daily a JOIN insights_people p ON p.user_id = a.user_id
         WHERE a.day BETWEEN $1 AND $2 AND a.source = 'chat' AND {MODEL} AND {GROUPS}"
    );
    filtered(&sql, filter).fetch_one(pool).await
}

#[derive(FromRow, Serialize)]
pub(crate) struct GradeWeek {
    pub(crate) week: String,
    pub(crate) graded: i64,
    pub(crate) points_earned: i64,
    pub(crate) points_possible: i64,
}

pub(crate) async fn grades(pool: &PgPool, filter: &Filter) -> Result<Vec<GradeWeek>, sqlx::Error> {
    let people = people();
    let sql = format!(
        "SELECT to_char(date_trunc('week', l.day), 'YYYY-MM-DD') AS week,
                sum(l.graded)::bigint AS graded, sum(l.points_earned)::bigint AS points_earned,
                sum(l.points_possible)::bigint AS points_possible
         FROM insights_lab_daily l JOIN insights_people p ON p.user_id = l.user_id
         WHERE l.day BETWEEN $1 AND $2 AND l.graded > 0 AND {people}
         GROUP BY 1 ORDER BY 1"
    );
    filtered(&sql, filter).fetch_all(pool).await
}

#[derive(FromRow)]
pub(crate) struct FacultyRow {
    #[sqlx(flatten)]
    pub(crate) person: PersonRow,
    pub(crate) labs_authored: i64,
    pub(crate) lab_edits: i64,
    pub(crate) assignments: i64,
    pub(crate) class_slots: i64,
    pub(crate) class_hours: f64,
}

pub(crate) async fn faculty(
    pool: &PgPool,
    filter: &Filter,
) -> Result<Vec<FacultyRow>, sqlx::Error> {
    let people = people();
    let sql = format!(
        "SELECT p.pseudonym, p.display_name, p.email, p.role, p.departments, p.cohorts,
                coalesce(sum(a.labs_authored), 0)::bigint AS labs_authored,
                coalesce(sum(a.lab_edits), 0)::bigint AS lab_edits,
                coalesce(sum(a.assignments), 0)::bigint AS assignments,
                coalesce(sum(a.class_slots), 0)::bigint AS class_slots,
                coalesce(sum(a.class_hours), 0)::float8 AS class_hours
         FROM insights_people p
         LEFT JOIN insights_daily a ON a.user_id = p.user_id AND a.day BETWEEN $1 AND $2
         WHERE {people}
         GROUP BY p.user_id
         ORDER BY assignments DESC, lab_edits DESC, labs_authored DESC, p.pseudonym"
    );
    filtered(&sql, filter).fetch_all(pool).await
}

#[derive(FromRow, Serialize)]
pub(crate) struct ClassEngagement {
    pub(crate) cohort_id: Uuid,
    pub(crate) cohort: String,
    pub(crate) department: Option<String>,
    pub(crate) enrolled: i64,
    pub(crate) active: i64,
    pub(crate) lab_completions: i64,
    pub(crate) chat_turns: i64,
    pub(crate) points_earned: i64,
    pub(crate) points_possible: i64,
}

pub(crate) async fn classes(
    pool: &PgPool,
    filter: &Filter,
) -> Result<Vec<ClassEngagement>, sqlx::Error> {
    let sql = "SELECT m.cohort_id, m.cohort, m.department, count(DISTINCT m.user_id) AS enrolled,
                count(DISTINCT a.user_id) AS active,
                coalesce(sum(a.lab_completions), 0)::bigint AS lab_completions,
                coalesce(sum(a.chat_turns), 0)::bigint AS chat_turns,
                coalesce(sum(a.points_earned), 0)::bigint AS points_earned,
                coalesce(sum(a.points_possible), 0)::bigint AS points_possible
         FROM insights_memberships m
         LEFT JOIN insights_daily a ON a.user_id = m.user_id AND a.day BETWEEN $1 AND $2
         WHERE m.relation = 'student' AND ($4::uuid IS NULL OR m.cohort_id = $4)
           AND ($5::text IS NULL OR m.department = $5)
         GROUP BY m.cohort_id, m.cohort, m.department
         ORDER BY m.cohort";
    filtered(sql, filter).fetch_all(pool).await
}

#[derive(FromRow)]
pub(crate) struct ResearcherRow {
    #[sqlx(flatten)]
    pub(crate) person: PersonRow,
    pub(crate) gpu_hours: f64,
    pub(crate) bookings: i64,
    pub(crate) finetune_runs: i64,
    pub(crate) finetune_succeeded: i64,
    pub(crate) finetune_failed: i64,
    pub(crate) datasets: i64,
    pub(crate) requests: i64,
}

pub(crate) async fn researchers(
    pool: &PgPool,
    filter: &Filter,
) -> Result<Vec<ResearcherRow>, sqlx::Error> {
    let people = people();
    let sql = format!(
        "SELECT p.pseudonym, p.display_name, p.email, p.role, p.departments, p.cohorts,
                coalesce(sum(a.gpu_hours), 0)::float8 AS gpu_hours,
                coalesce(sum(a.bookings), 0)::bigint AS bookings,
                coalesce(sum(a.finetune_runs), 0)::bigint AS finetune_runs,
                coalesce(sum(a.finetune_succeeded), 0)::bigint AS finetune_succeeded,
                coalesce(sum(a.finetune_failed), 0)::bigint AS finetune_failed,
                coalesce(sum(a.datasets), 0)::bigint AS datasets,
                coalesce(sum(a.requests), 0)::bigint AS requests
         FROM insights_people p
         LEFT JOIN insights_daily a ON a.user_id = p.user_id AND a.day BETWEEN $1 AND $2
         WHERE {people}
         GROUP BY p.user_id
         ORDER BY gpu_hours DESC, finetune_runs DESC, p.pseudonym"
    );
    filtered(&sql, filter).fetch_all(pool).await
}

#[derive(FromRow, Serialize)]
pub(crate) struct ModelUse {
    pub(crate) model: String,
    pub(crate) requests: i64,
    pub(crate) errors: i64,
    pub(crate) input_tokens: i64,
    pub(crate) output_tokens: i64,
    pub(crate) people: i64,
    pub(crate) error_rate: Option<f64>,
}

pub(crate) async fn model_use(
    pool: &PgPool,
    filter: &Filter,
) -> Result<Vec<ModelUse>, sqlx::Error> {
    let people = people();
    let sql = format!(
        "SELECT a.model, sum(a.requests)::bigint AS requests, sum(a.errors)::bigint AS errors,
                sum(a.input_tokens)::bigint AS input_tokens,
                sum(a.output_tokens)::bigint AS output_tokens,
                count(DISTINCT a.user_id) AS people,
                sum(a.errors)::float8 / nullif(sum(a.requests), 0) AS error_rate
         FROM insights_ai_daily a JOIN insights_people p ON p.user_id = a.user_id
         WHERE a.day BETWEEN $1 AND $2 AND {MODEL} AND {people}
         GROUP BY a.model ORDER BY requests DESC, a.model"
    );
    filtered(&sql, filter).fetch_all(pool).await
}

#[derive(FromRow)]
pub(crate) struct LatencyCount {
    pub(crate) model: String,
    pub(crate) bucket: i64,
    pub(crate) requests: f64,
}

pub(crate) async fn latency(
    pool: &PgPool,
    filter: &Filter,
) -> Result<Vec<LatencyCount>, sqlx::Error> {
    let people = people();
    let sql = format!(
        "SELECT a.model, h.bucket - 1 AS bucket, sum(h.requests)::float8 AS requests
         FROM insights_ai_daily a JOIN insights_people p ON p.user_id = a.user_id
         CROSS JOIN LATERAL unnest(a.latency) WITH ORDINALITY AS h (requests, bucket)
         WHERE a.day BETWEEN $1 AND $2 AND {MODEL} AND {people}
         GROUP BY a.model, h.bucket"
    );
    filtered(&sql, filter).fetch_all(pool).await
}

#[derive(FromRow, Serialize)]
pub(crate) struct HourCount {
    pub(crate) weekday: i32,
    pub(crate) hour: i32,
    pub(crate) requests: i64,
}

pub(crate) async fn peak_hours(
    pool: &PgPool,
    filter: &Filter,
) -> Result<Vec<HourCount>, sqlx::Error> {
    let people = people();
    let sql = format!(
        "SELECT date_part('isodow', a.day)::int AS weekday, (h.hour - 1)::int AS hour,
                sum(h.requests)::bigint AS requests
         FROM insights_ai_daily a JOIN insights_people p ON p.user_id = a.user_id
         CROSS JOIN LATERAL unnest(a.hours) WITH ORDINALITY AS h (requests, hour)
         WHERE a.day BETWEEN $1 AND $2 AND {MODEL} AND {people}
         GROUP BY 1, 2 HAVING sum(h.requests) > 0 ORDER BY 1, 2"
    );
    filtered(&sql, filter).fetch_all(pool).await
}

#[derive(FromRow, Serialize)]
pub(crate) struct AttachmentUse {
    pub(crate) kind: String,
    pub(crate) attachments: i64,
    pub(crate) people: i64,
}

pub(crate) async fn attachments(
    pool: &PgPool,
    filter: &Filter,
) -> Result<Vec<AttachmentUse>, sqlx::Error> {
    let people = people();
    let sql = format!(
        "SELECT x.kind, sum(x.attachments)::bigint AS attachments, count(DISTINCT x.user_id) AS people
         FROM insights_attachments_daily x JOIN insights_people p ON p.user_id = x.user_id
         WHERE x.day BETWEEN $1 AND $2 AND {people}
         GROUP BY x.kind ORDER BY attachments DESC, x.kind"
    );
    filtered(&sql, filter).fetch_all(pool).await
}

#[derive(FromRow, Serialize)]
pub(crate) struct Summary {
    pub(crate) week: String,
    pub(crate) model: String,
    pub(crate) text: String,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) created_at: OffsetDateTime,
}

pub(crate) async fn summaries(pool: &PgPool) -> Result<Vec<Summary>, sqlx::Error> {
    sqlx::query_as(
        "SELECT to_char(week, 'YYYY-MM-DD') AS week, model, summary AS text, created_at
         FROM insights_summaries ORDER BY insights_summaries.week DESC LIMIT 12",
    )
    .fetch_all(pool)
    .await
}

pub(crate) async fn has_summary(pool: &PgPool, week: Date) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM insights_summaries WHERE week = $1)")
        .bind(week)
        .fetch_one(pool)
        .await
}

pub(crate) async fn save_summary(
    pool: &PgPool,
    week: Date,
    model: &str,
    summary: &str,
    figures: &serde_json::Value,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO insights_summaries (week, model, summary, figures, created_at)
         VALUES ($1, $2, $3, $4, $5)
         ON CONFLICT (week) DO UPDATE SET model = $2, summary = $3, figures = $4, created_at = $5",
    )
    .bind(week)
    .bind(model)
    .bind(summary)
    .bind(figures)
    .bind(at)
    .execute(pool)
    .await?;
    Ok(())
}

pub(crate) async fn summary_subscribers(pool: &PgPool) -> Result<Vec<Uuid>, sqlx::Error> {
    sqlx::query_scalar("SELECT user_id FROM insights_summary_subscribers ORDER BY user_id")
        .fetch_all(pool)
        .await
}

pub(crate) async fn subscribed(pool: &PgPool, user: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM insights_summary_subscribers WHERE user_id = $1)",
    )
    .bind(user)
    .fetch_one(pool)
    .await
}

pub(crate) async fn subscribe(
    pool: &PgPool,
    user: Uuid,
    at: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO insights_summary_subscribers (user_id, subscribed_at) VALUES ($1, $2) \
         ON CONFLICT (user_id) DO NOTHING",
    )
    .bind(user)
    .bind(at)
    .execute(pool)
    .await
    .map(drop)
}

pub(crate) async fn unsubscribe(pool: &PgPool, user: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM insights_summary_subscribers WHERE user_id = $1")
        .bind(user)
        .execute(pool)
        .await
        .map(drop)
}

#[derive(FromRow)]
pub(crate) struct PersonWeek {
    pub(crate) pseudonym: String,
    pub(crate) display_name: String,
    pub(crate) role: String,
    pub(crate) cohorts: Option<String>,
    pub(crate) signins: i64,
    pub(crate) active_days: i64,
    pub(crate) requests: i64,
    pub(crate) chat_turns: i64,
    pub(crate) lab_starts: i64,
    pub(crate) lab_completions: i64,
    pub(crate) graded: i64,
    pub(crate) points_earned: i64,
    pub(crate) points_possible: i64,
    pub(crate) gpu_hours: f64,
    pub(crate) named_here: bool,
}

#[derive(FromRow, Serialize)]
pub(crate) struct BatchChoice {
    pub(crate) id: Uuid,
    name: String,
}

impl BatchChoice {
    pub(crate) fn new(id: Uuid, name: String) -> Self {
        Self { id, name }
    }
}

#[derive(FromRow)]
pub(crate) struct ReportSubscriber {
    pub(crate) user_id: Uuid,
}

pub(crate) async fn all_batches(pool: &PgPool) -> Result<Vec<BatchChoice>, sqlx::Error> {
    sqlx::query_as(
        "SELECT DISTINCT cohort_id AS id, cohort AS name FROM insights_memberships ORDER BY name",
    )
    .fetch_all(pool)
    .await
}

pub(crate) async fn batch_names(
    pool: &PgPool,
    batches: &[Uuid],
) -> Result<Vec<String>, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT DISTINCT cohort FROM insights_memberships WHERE cohort_id = ANY($1) ORDER BY cohort",
    )
    .bind(batches)
    .fetch_all(pool)
    .await
}

pub(crate) async fn people_week(
    pool: &PgPool,
    batches: Option<&[Uuid]>,
    named_batches: &[Uuid],
    week: Date,
) -> Result<Vec<PersonWeek>, sqlx::Error> {
    sqlx::query_as(
        "SELECT p.pseudonym, p.display_name, p.role,
                CASE WHEN $1::uuid[] IS NULL THEN p.cohorts
                     ELSE (SELECT string_agg(DISTINCT m.cohort, ', ' ORDER BY m.cohort)
                           FROM insights_memberships m
                           WHERE m.user_id = p.user_id AND m.cohort_id = ANY($1)) END AS cohorts,
                COALESCE(sum(d.signins), 0)::bigint AS signins,
                count(DISTINCT d.day) FILTER (WHERE d.signins + d.requests + d.chat_turns + d.lab_starts > 0)::bigint AS active_days,
                COALESCE(sum(d.requests), 0)::bigint AS requests,
                COALESCE(sum(d.chat_turns), 0)::bigint AS chat_turns,
                COALESCE(sum(d.lab_starts), 0)::bigint AS lab_starts,
                COALESCE(sum(d.lab_completions), 0)::bigint AS lab_completions,
                COALESCE(sum(d.graded), 0)::bigint AS graded,
                COALESCE(sum(d.points_earned), 0)::bigint AS points_earned,
                COALESCE(sum(d.points_possible), 0)::bigint AS points_possible,
                COALESCE(sum(d.gpu_hours), 0)::double precision AS gpu_hours,
                EXISTS (SELECT 1 FROM insights_memberships n
                        WHERE n.user_id = p.user_id AND n.relation = 'student'
                          AND n.cohort_id = ANY($4)) AS named_here
         FROM insights_people p
         LEFT JOIN insights_daily d ON d.user_id = p.user_id AND d.day BETWEEN $2 AND $3
         WHERE $1::uuid[] IS NULL OR p.user_id IN (
             SELECT m.user_id FROM insights_memberships m
             WHERE m.relation = 'student' AND m.cohort_id = ANY($1))
         GROUP BY p.user_id, p.pseudonym, p.display_name, p.role, p.cohorts
         ORDER BY p.display_name, p.user_id",
    )
    .bind(batches)
    .bind(week)
    .bind(week.saturating_add(time::Duration::days(6)))
    .bind(named_batches)
    .fetch_all(pool)
    .await
}

pub(crate) async fn report_subscribed(pool: &PgPool, user: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM insights_report_subscribers WHERE user_id = $1)",
    )
    .bind(user)
    .fetch_one(pool)
    .await
}

pub(crate) async fn subscribe_report(
    pool: &PgPool,
    user: Uuid,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    sqlx::query(
        "INSERT INTO insights_report_subscribers (user_id, subscribed_at) VALUES ($1, $2)
         ON CONFLICT (user_id) DO NOTHING",
    )
    .bind(user)
    .bind(now)
    .execute(pool)
    .await?;
    Ok(())
}

pub(crate) async fn unsubscribe_report(pool: &PgPool, user: Uuid) -> Result<(), sqlx::Error> {
    sqlx::query("DELETE FROM insights_report_subscribers WHERE user_id = $1")
        .bind(user)
        .execute(pool)
        .await?;
    Ok(())
}

pub(crate) async fn report_subscribers(
    pool: &PgPool,
) -> Result<Vec<ReportSubscriber>, sqlx::Error> {
    sqlx::query_as("SELECT user_id FROM insights_report_subscribers ORDER BY user_id")
        .fetch_all(pool)
        .await
}
