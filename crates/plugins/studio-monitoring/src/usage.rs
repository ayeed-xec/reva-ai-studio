use std::collections::BTreeMap;
use std::time::Duration;

use axum::extract::{Query, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool};
use studio_db::audit::{AuditId, NewAuditEvent};
use studio_plugin::{Caller, PluginState, Problem};
use time::format_description::well_known::Iso8601;
use time::{Date, OffsetDateTime, UtcOffset};
use uuid::Uuid;

use crate::fleet::Fleet;
use crate::occupant;

const IST: UtcOffset = match UtcOffset::from_hms(5, 30, 0) {
    Ok(offset) => offset,
    Err(_) => UtcOffset::UTC,
};
const DEFAULT_DAYS: i64 = 29;
const MAX_RANGE_DAYS: i64 = 731;
const RETENTION_DAYS: u64 = 10;
const SECONDS_PER_DAY: u64 = 86_400;
const EXPORT_PATH: &str = "/api/monitoring/usage/export";
const REQUEST_ID: &str = "x-request-id";

const SPANS: &str = "WITH period AS (
        SELECT ($1::date)::timestamp AT TIME ZONE 'Asia/Kolkata' AS opens,
               least(($2::date + 1)::timestamp AT TIME ZONE 'Asia/Kolkata', $3) AS closes
    ),
    spans AS (
        SELECT s.user_id, s.gpu,
               greatest(s.started_at, p.opens) AS starts,
               least(coalesce(s.ended_at, $3), p.closes) AS ends
        FROM monitoring_gpu_spans s, period p
        WHERE s.started_at < p.closes AND coalesce(s.ended_at, $3) > p.opens
          AND least(coalesce(s.ended_at, $3), p.closes) > greatest(s.started_at, p.opens)
    )";

#[derive(Deserialize, Default)]
pub(crate) struct UsageQuery {
    from: Option<String>,
    to: Option<String>,
    bucket: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Bucket {
    Day,
    Week,
}

impl Bucket {
    fn name(self) -> &'static str {
        match self {
            Self::Day => "day",
            Self::Week => "week",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Period {
    pub(crate) from: Date,
    pub(crate) to: Date,
    pub(crate) bucket: Bucket,
}

impl UsageQuery {
    pub(crate) fn period(&self, now: OffsetDateTime) -> Result<Period, Problem> {
        let bucket = match self.bucket.as_deref() {
            None | Some("day") => Bucket::Day,
            Some("week") => Bucket::Week,
            Some(other) => {
                return Err(invalid(format!(
                    "Group by day or week; {other:?} is not one of them."
                )));
            }
        };
        let to = date(self.to.as_deref(), "end")?.unwrap_or_else(|| now.to_offset(IST).date());
        let from = date(self.from.as_deref(), "start")?
            .unwrap_or_else(|| to.saturating_sub(time::Duration::days(DEFAULT_DAYS)));
        if from > to {
            return Err(invalid(
                "The start date is after the end date. Choose a start on or before the end.",
            ));
        }
        if (to - from).whole_days() > MAX_RANGE_DAYS {
            return Err(invalid("Choose a range of at most two years."));
        }
        Ok(Period { from, to, bucket })
    }
}

fn date(value: Option<&str>, name: &str) -> Result<Option<Date>, Problem> {
    match value.map(str::trim).filter(|value| !value.is_empty()) {
        None => Ok(None),
        Some(value) => Date::parse(value, &Iso8601::DATE).map(Some).map_err(|_| {
            invalid(format!(
                "The {name} date {value:?} is not a date; use the form 2026-12-31."
            ))
        }),
    }
}

fn invalid(message: impl Into<String>) -> Problem {
    Problem::new(StatusCode::BAD_REQUEST, "invalid_usage_range", message)
}

fn unavailable(error: &dyn std::fmt::Display) -> Problem {
    tracing::error!(%error, "the GPU usage report could not be read");
    Problem::new(
        StatusCode::SERVICE_UNAVAILABLE,
        "usage_unavailable",
        "The GPU usage report could not be read. Try again in a minute; if it keeps failing, tell the platform administrator.",
    )
}

#[derive(FromRow)]
struct UseRow {
    user_id: Uuid,
    name: Option<String>,
    email: Option<String>,
    role: Option<String>,
    batches: Option<String>,
    gpu: String,
    hours: f64,
    sessions: i64,
    last_used_at: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct PersonUse {
    pub(crate) user_id: Uuid,
    pub(crate) name: String,
    pub(crate) email: Option<String>,
    pub(crate) role: String,
    pub(crate) batches: Option<String>,
    pub(crate) gpu_hours: BTreeMap<String, f64>,
    pub(crate) total_gpu_hours: f64,
    pub(crate) sessions: i64,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) last_used_at: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Serialize, FromRow)]
pub(crate) struct UsePoint {
    pub(crate) start: String,
    pub(crate) gpu_hours: f64,
    pub(crate) people: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize)]
pub(crate) struct UsageReport {
    pub(crate) from: String,
    pub(crate) to: String,
    pub(crate) bucket: &'static str,
    pub(crate) people: usize,
    pub(crate) gpu_hours: f64,
    pub(crate) sessions: i64,
    pub(crate) series: Vec<UsePoint>,
    pub(crate) rows: Vec<PersonUse>,
}

pub(crate) async fn people(
    pool: &PgPool,
    period: Period,
    now: OffsetDateTime,
) -> Result<Vec<PersonUse>, sqlx::Error> {
    let sql = format!(
        "{SPANS}
        SELECT g.user_id, p.display_name AS name, p.email, p.role, p.batches, g.gpu,
               g.hours, g.sessions, g.last_used_at
        FROM (SELECT user_id, gpu,
                     extract(epoch FROM sum(ends - starts))::float8 / 3600 AS hours,
                     count(*) AS sessions, max(ends) AS last_used_at
              FROM spans GROUP BY user_id, gpu) g
        LEFT JOIN monitoring_people p ON p.user_id = g.user_id"
    );
    let rows = sqlx::query_as::<_, UseRow>(&sql)
        .bind(period.from)
        .bind(period.to)
        .bind(now)
        .fetch_all(pool)
        .await?;
    let mut people: BTreeMap<Uuid, PersonUse> = BTreeMap::new();
    for row in rows {
        let person = people.entry(row.user_id).or_insert_with(|| PersonUse {
            user_id: row.user_id,
            name: row.name.unwrap_or_else(|| row.user_id.to_string()),
            email: row.email,
            role: row.role.unwrap_or_else(|| "unknown".to_owned()),
            batches: row.batches,
            gpu_hours: BTreeMap::new(),
            total_gpu_hours: 0.0,
            sessions: 0,
            last_used_at: row.last_used_at,
        });
        person.gpu_hours.insert(row.gpu, row.hours);
        person.total_gpu_hours += row.hours;
        person.sessions += row.sessions;
        person.last_used_at = person.last_used_at.max(row.last_used_at);
    }
    let mut people: Vec<PersonUse> = people.into_values().collect();
    people.sort_by(|left, right| {
        right
            .total_gpu_hours
            .total_cmp(&left.total_gpu_hours)
            .then_with(|| left.name.cmp(&right.name))
    });
    Ok(people)
}

pub(crate) async fn series(
    pool: &PgPool,
    period: Period,
    now: OffsetDateTime,
) -> Result<Vec<UsePoint>, sqlx::Error> {
    let sql = format!(
        "{SPANS},
        buckets AS (
            SELECT local::date AS day,
                   local AT TIME ZONE 'Asia/Kolkata' AS opens,
                   (local + ('1 ' || $4)::interval) AT TIME ZONE 'Asia/Kolkata' AS closes
            FROM generate_series(date_trunc($4, $1::date::timestamp), $2::date::timestamp,
                                 ('1 ' || $4)::interval) AS local
        )
        SELECT to_char(b.day, 'YYYY-MM-DD') AS start,
               coalesce(extract(epoch FROM sum(least(s.ends, b.closes) - greatest(s.starts, b.opens)))::float8 / 3600, 0)
                   AS gpu_hours,
               count(DISTINCT s.user_id) AS people
        FROM buckets b
        LEFT JOIN spans s ON s.starts < b.closes AND s.ends > b.opens
        GROUP BY b.day ORDER BY b.day"
    );
    sqlx::query_as::<_, UsePoint>(&sql)
        .bind(period.from)
        .bind(period.to)
        .bind(now)
        .bind(period.bucket.name())
        .fetch_all(pool)
        .await
}

pub(crate) async fn report(
    pool: &PgPool,
    period: Period,
    now: OffsetDateTime,
) -> Result<UsageReport, sqlx::Error> {
    let (rows, series) = futures::try_join!(people(pool, period, now), series(pool, period, now))?;
    Ok(UsageReport {
        from: period.from.to_string(),
        to: period.to.to_string(),
        bucket: period.bucket.name(),
        people: rows.len(),
        gpu_hours: rows.iter().map(|row| row.total_gpu_hours).sum(),
        sessions: rows.iter().map(|row| row.sessions).sum(),
        series,
        rows,
    })
}

pub(crate) async fn show(
    State(state): State<PluginState>,
    Query(query): Query<UsageQuery>,
) -> Result<Json<UsageReport>, Problem> {
    let now = state.clock.now();
    let period = query.period(now)?;
    report(state.db.pool(), period, now)
        .await
        .map(Json)
        .map_err(|error| unavailable(&error))
}

pub(crate) async fn export(
    State(state): State<PluginState>,
    caller: Caller,
    headers: HeaderMap,
    Query(query): Query<UsageQuery>,
) -> Result<Response, Problem> {
    let now = state.clock.now();
    let period = query.period(now)?;
    let pool = state.db.pool();
    let rows = people(pool, period, now)
        .await
        .map_err(|error| unavailable(&error))?;
    let body = csv_of(&rows).map_err(|error| unavailable(&error))?;
    let id = AuditId::generate();
    let recorded = async {
        studio_db::store::begin_audit(
            pool,
            &NewAuditEvent {
                id,
                request_id: headers
                    .get(REQUEST_ID)
                    .and_then(|value| value.to_str().ok())
                    .unwrap_or_default(),
                actor: Some(caller.user().as_uuid()),
                method: "GET",
                path: EXPORT_PATH,
                plugin: Some("monitoring"),
                at: now,
            },
        )
        .await?;
        studio_db::store::finish_audit(pool, id, StatusCode::OK.as_u16(), now).await
    };
    recorded.await.map_err(|error| unavailable(&error))?;
    Ok((
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8".to_owned()),
            (
                header::CONTENT_DISPOSITION,
                format!(
                    "attachment; filename=\"gpu-usage-{}-to-{}.csv\"",
                    period.from, period.to
                ),
            ),
        ],
        body,
    )
        .into_response())
}

fn csv_of(rows: &[PersonUse]) -> Result<String, csv::Error> {
    let gpus: Vec<&String> = rows
        .iter()
        .flat_map(|row| row.gpu_hours.keys())
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect();
    let mut writer = csv::Writer::from_writer(Vec::new());
    let mut heading: Vec<String> = ["person_id", "name", "email", "role", "batches"]
        .map(str::to_owned)
        .to_vec();
    heading.extend(gpus.iter().map(|gpu| format!("gpu_hours_{gpu}")));
    heading.extend(["total_gpu_hours", "sessions", "last_used_at"].map(str::to_owned));
    writer.write_record(&heading)?;
    for row in rows {
        let mut record = vec![
            row.user_id.to_string(),
            row.name.clone(),
            row.email.clone().unwrap_or_default(),
            row.role.clone(),
            row.batches.clone().unwrap_or_default(),
        ];
        record.extend(gpus.iter().map(|gpu| {
            row.gpu_hours
                .get(*gpu)
                .map_or_else(String::new, |hours| format!("{hours:.2}"))
        }));
        record.push(format!("{:.2}", row.total_gpu_hours));
        record.push(row.sessions.to_string());
        record.push(
            row.last_used_at
                .format(&time::format_description::well_known::Rfc3339)
                .unwrap_or_default(),
        );
        writer.write_record(&record)?;
    }
    let bytes = writer
        .into_inner()
        .map_err(|error| csv::Error::from(error.into_error()))?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

#[derive(Serialize)]
pub(crate) struct UnattributedBoard {
    window_days: u64,
    problem: Option<String>,
    pods: Vec<UnattributedPod>,
}

#[derive(Serialize)]
struct UnattributedPod {
    namespace: String,
    pod: String,
    memory_byte_hours: f64,
}

pub(crate) async fn unattributed(Extension(fleet): Extension<Fleet>) -> Json<UnattributedBoard> {
    let window = Duration::from_secs(RETENTION_DAYS * SECONDS_PER_DAY);
    let (mut pods, problem) = match fleet.gpu_memory_by_pod(window).await {
        Ok(found) => (
            found
                .into_iter()
                .filter(|held| !occupant::started_by_studio(&held.pod))
                .map(|held| UnattributedPod {
                    namespace: held.pod.namespace,
                    pod: held.pod.pod,
                    memory_byte_hours: held.byte_hours,
                })
                .collect::<Vec<_>>(),
            None,
        ),
        Err(error) => (Vec::new(), Some(error.to_string())),
    };
    pods.sort_by(|left, right| right.memory_byte_hours.total_cmp(&left.memory_byte_hours));
    Json(UnattributedBoard {
        window_days: RETENTION_DAYS,
        problem,
        pods,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Result<OffsetDateTime, time::error::Parse> {
        OffsetDateTime::parse(text, &time::format_description::well_known::Rfc3339)
    }

    #[test]
    fn the_default_period_is_the_last_thirty_india_days() -> Result<(), Box<dyn std::error::Error>>
    {
        let period = UsageQuery::default()
            .period(at("2026-12-03T20:00:00Z")?)
            .map_err(|_| "the default period was refused")?;
        assert_eq!(period.to.to_string(), "2026-12-04");
        assert_eq!(period.from.to_string(), "2026-11-05");
        assert_eq!(period.bucket, Bucket::Day);
        Ok(())
    }

    #[test]
    fn a_backwards_or_unknown_range_is_refused() -> Result<(), Box<dyn std::error::Error>> {
        let now = at("2026-12-04T00:00:00Z")?;
        let backwards = UsageQuery {
            from: Some("2026-12-04".to_owned()),
            to: Some("2026-12-01".to_owned()),
            bucket: None,
        };
        let monthly = UsageQuery {
            bucket: Some("month".to_owned()),
            ..UsageQuery::default()
        };
        assert!(backwards.period(now).is_err());
        assert!(monthly.period(now).is_err());
        Ok(())
    }

    #[test]
    fn the_csv_has_a_column_for_each_kind_of_gpu_used() -> Result<(), Box<dyn std::error::Error>> {
        let row = PersonUse {
            user_id: Uuid::nil(),
            name: "Asha, R".to_owned(),
            email: Some("asha@reva.edu.in".to_owned()),
            role: "student".to_owned(),
            batches: None,
            gpu_hours: BTreeMap::from([("gpu".to_owned(), 1.5), ("mig-1g.24gb".to_owned(), 2.0)]),
            total_gpu_hours: 3.5,
            sessions: 2,
            last_used_at: at("2026-12-04T10:00:00Z")?,
        };
        let document = csv_of(&[row])?;
        let mut lines = document.lines();
        assert_eq!(
            lines.next(),
            Some(
                "person_id,name,email,role,batches,gpu_hours_gpu,gpu_hours_mig-1g.24gb,total_gpu_hours,sessions,last_used_at"
            )
        );
        assert_eq!(
            lines.next(),
            Some(
                "00000000-0000-0000-0000-000000000000,\"Asha, R\",asha@reva.edu.in,student,,1.50,2.00,3.50,2,2026-12-04T10:00:00Z"
            )
        );
        Ok(())
    }
}
