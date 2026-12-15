mod pdf;
mod xlsx;

use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use sqlx::{FromRow, PgPool};
use studio_plugin::events::{AttachedFile, NotificationRequested, NotificationWithFiles};
use studio_plugin::{Caller, PluginState, Problem, UserId};
use time::format_description::well_known::Iso8601;
use time::{Date, Duration};
use uuid::Uuid;

use crate::filter::IST;
use crate::refresh::InsightsError;
use crate::report::unavailable;
use crate::summary::last_full_week;
use crate::{VIEW, VIEW_PEOPLE};

const TOPIC: &str = "insights.weekly_report";
pub(crate) const XLSX: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheet";
pub(crate) const PDF: &str = "application/pdf";

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Cell {
    Text(String),
    Number(f64),
}

impl Cell {
    fn shown(&self) -> String {
        match self {
            Self::Text(text) => text.clone(),
            Self::Number(value) if value.fract() == 0.0 => format!("{value:.0}"),
            Self::Number(value) => format!("{value:.1}"),
        }
    }
}

pub(crate) struct Sheet {
    pub(crate) name: String,
    pub(crate) columns: Vec<&'static str>,
    pub(crate) rows: Vec<Vec<Cell>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Reach {
    Studio,
    Batches(Vec<Uuid>),
}

#[derive(Clone, Debug)]
pub(crate) struct Audience {
    pub(crate) reach: Reach,
    pub(crate) named: bool,
}

#[derive(FromRow)]
struct PersonWeek {
    pseudonym: String,
    display_name: String,
    role: String,
    cohorts: Option<String>,
    signins: i64,
    active_days: i64,
    requests: i64,
    chat_turns: i64,
    lab_starts: i64,
    lab_completions: i64,
    graded: i64,
    points_earned: i64,
    points_possible: i64,
    gpu_hours: f64,
}

#[derive(FromRow, Serialize)]
pub(crate) struct BatchChoice {
    id: Uuid,
    name: String,
}

#[derive(Deserialize)]
pub(crate) struct ReportQuery {
    format: Option<String>,
    week: Option<String>,
    batch: Option<Uuid>,
}

#[derive(Serialize)]
pub(crate) struct ReportOptions {
    whole_studio: bool,
    batches: Vec<BatchChoice>,
    week: String,
    subscribed: bool,
}

#[derive(Serialize, Deserialize)]
pub(crate) struct ReportMail {
    subscribed: bool,
}

pub(crate) struct Built {
    pub(crate) xlsx: Vec<u8>,
    pub(crate) pdf: Vec<u8>,
}

fn forbidden(message: &str) -> Problem {
    Problem::new(StatusCode::FORBIDDEN, "report_out_of_reach", message)
}

fn invalid(message: String) -> Problem {
    Problem::new(StatusCode::BAD_REQUEST, "invalid_report_request", message)
}

pub(crate) async fn taught_batches(
    pool: &PgPool,
    user: Uuid,
) -> Result<Vec<BatchChoice>, sqlx::Error> {
    sqlx::query_as(
        "SELECT DISTINCT cohort_id AS id, cohort AS name FROM insights_memberships
         WHERE user_id = $1 AND relation = 'faculty' ORDER BY name",
    )
    .bind(user)
    .fetch_all(pool)
    .await
}

async fn all_batches(pool: &PgPool) -> Result<Vec<BatchChoice>, sqlx::Error> {
    sqlx::query_as(
        "SELECT DISTINCT cohort_id AS id, cohort AS name FROM insights_memberships ORDER BY name",
    )
    .fetch_all(pool)
    .await
}

pub(crate) async fn audience_of(
    pool: &PgPool,
    whole_studio: bool,
    named: bool,
    user: Uuid,
    batch: Option<Uuid>,
) -> Result<Audience, Problem> {
    if whole_studio {
        return Ok(Audience {
            reach: batch.map_or(Reach::Studio, |batch| Reach::Batches(vec![batch])),
            named,
        });
    }
    let taught: Vec<Uuid> = taught_batches(pool, user)
        .await
        .map_err(|error| unavailable(&error))?
        .into_iter()
        .map(|choice| choice.id)
        .collect();
    let reach = match batch {
        Some(batch) if taught.contains(&batch) => vec![batch],
        Some(_) => {
            return Err(forbidden(
                "You can download the weekly report only for the batches you mentor.",
            ));
        }
        None if taught.is_empty() => {
            return Err(forbidden(
                "You do not mentor any batch yet, so there is no weekly report for you.",
            ));
        }
        None => taught,
    };
    Ok(Audience {
        reach: Reach::Batches(reach),
        named: true,
    })
}

async fn people_week(
    pool: &PgPool,
    reach: &Reach,
    week: Date,
) -> Result<Vec<PersonWeek>, sqlx::Error> {
    let batches: Option<Vec<Uuid>> = match reach {
        Reach::Studio => None,
        Reach::Batches(batches) => Some(batches.clone()),
    };
    sqlx::query_as(
        "SELECT p.pseudonym, p.display_name, p.role, p.cohorts,
                COALESCE(sum(d.signins), 0)::bigint AS signins,
                count(DISTINCT d.day) FILTER (WHERE d.signins + d.requests + d.chat_turns + d.lab_starts > 0)::bigint AS active_days,
                COALESCE(sum(d.requests), 0)::bigint AS requests,
                COALESCE(sum(d.chat_turns), 0)::bigint AS chat_turns,
                COALESCE(sum(d.lab_starts), 0)::bigint AS lab_starts,
                COALESCE(sum(d.lab_completions), 0)::bigint AS lab_completions,
                COALESCE(sum(d.graded), 0)::bigint AS graded,
                COALESCE(sum(d.points_earned), 0)::bigint AS points_earned,
                COALESCE(sum(d.points_possible), 0)::bigint AS points_possible,
                COALESCE(sum(d.gpu_hours), 0)::double precision AS gpu_hours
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
    .bind(week.saturating_add(Duration::days(6)))
    .fetch_all(pool)
    .await
}

fn text(value: impl Into<String>) -> Cell {
    Cell::Text(value.into())
}

#[allow(clippy::cast_precision_loss)]
fn count(value: i64) -> Cell {
    Cell::Number(value as f64)
}

fn sheets(people: &[PersonWeek], named: bool, scope: &str, week: Date) -> Vec<Sheet> {
    let who = |person: &PersonWeek| {
        text(if named {
            person.display_name.clone()
        } else {
            person.pseudonym.clone()
        })
    };
    let batch = |person: &PersonWeek| text(person.cohorts.clone().unwrap_or_default());
    let sum = |pick: fn(&PersonWeek) -> i64| people.iter().map(pick).sum::<i64>();
    let gpu_minutes = |person: &PersonWeek| (person.gpu_hours * 60.0).round();
    let active = people
        .iter()
        .filter(|person| person.active_days > 0)
        .count();
    let summary = Sheet {
        name: "Summary".to_owned(),
        columns: vec!["Figure", "Value"],
        rows: vec![
            vec![text("Scope"), text(scope)],
            vec![text("Week starting"), text(week.to_string())],
            vec![
                text("People in scope"),
                count(i64::try_from(people.len()).unwrap_or(i64::MAX)),
            ],
            vec![
                text("Active people"),
                count(i64::try_from(active).unwrap_or(i64::MAX)),
            ],
            vec![text("Sign-ins"), count(sum(|p| p.signins))],
            vec![text("Lab starts"), count(sum(|p| p.lab_starts))],
            vec![text("Lab completions"), count(sum(|p| p.lab_completions))],
            vec![text("Graded submissions"), count(sum(|p| p.graded))],
            vec![
                text("GPU minutes"),
                Cell::Number(people.iter().map(gpu_minutes).sum()),
            ],
            vec![text("AI requests"), count(sum(|p| p.requests))],
            vec![text("Chat turns"), count(sum(|p| p.chat_turns))],
        ],
    };
    let sheet =
        |name: &str, columns: Vec<&'static str>, row: &dyn Fn(&PersonWeek) -> Vec<Cell>| Sheet {
            name: name.to_owned(),
            columns,
            rows: people
                .iter()
                .map(|person| {
                    let mut cells = vec![who(person), batch(person)];
                    cells.extend(row(person));
                    cells
                })
                .collect(),
        };
    vec![
        summary,
        sheet(
            "Attendance",
            vec!["Person", "Batch", "Role", "Sign-ins", "Active days"],
            &|p| vec![text(p.role.clone()), count(p.signins), count(p.active_days)],
        ),
        sheet(
            "Labs",
            vec!["Person", "Batch", "Lab starts", "Lab completions"],
            &|p| vec![count(p.lab_starts), count(p.lab_completions)],
        ),
        sheet(
            "Grades",
            vec![
                "Person",
                "Batch",
                "Graded",
                "Points earned",
                "Points possible",
            ],
            &|p| {
                vec![
                    count(p.graded),
                    count(p.points_earned),
                    count(p.points_possible),
                ]
            },
        ),
        sheet("GPU", vec!["Person", "Batch", "GPU minutes"], &|p| {
            vec![Cell::Number(gpu_minutes(p))]
        }),
        sheet(
            "AI usage",
            vec!["Person", "Batch", "AI requests", "Chat turns"],
            &|p| vec![count(p.requests), count(p.chat_turns)],
        ),
    ]
}

pub(crate) async fn build(
    pool: &PgPool,
    audience: &Audience,
    week: Date,
) -> Result<Built, InsightsError> {
    let people = people_week(pool, &audience.reach, week).await?;
    let scope = match &audience.reach {
        Reach::Studio => "the whole studio".to_owned(),
        Reach::Batches(batches) => {
            let names: Vec<String> = sqlx::query_scalar(
                "SELECT DISTINCT cohort FROM insights_memberships WHERE cohort_id = ANY($1) ORDER BY cohort",
            )
            .bind(batches)
            .fetch_all(pool)
            .await?;
            if names.is_empty() {
                "your batches".to_owned()
            } else {
                names.join(", ")
            }
        }
    };
    let sheets = sheets(&people, audience.named, &scope, week);
    let title = format!("REVA AI Studio weekly report, week of {week}, {scope}");
    Ok(Built {
        xlsx: xlsx::workbook(&sheets).map_err(|error| InsightsError::Invalid(error.to_string()))?,
        pdf: pdf::document(&title, &sheets)
            .map_err(|error| InsightsError::Invalid(error.to_string()))?,
    })
}

fn week_of(state: &PluginState, given: Option<&str>) -> Result<Date, Problem> {
    let today = state.clock.now().to_offset(IST).date();
    match given.map(str::trim).filter(|value| !value.is_empty()) {
        None => Ok(last_full_week(today)),
        Some(value) => {
            let date = Date::parse(value, &Iso8601::DATE).map_err(|_| {
                invalid(format!(
                    "The week {value:?} is not a date; use the form 2026-12-07."
                ))
            })?;
            Ok(date.saturating_sub(Duration::days(i64::from(
                date.weekday().number_days_from_monday(),
            ))))
        }
    }
}

pub(crate) async fn download(
    State(state): State<PluginState>,
    caller: Caller,
    Query(query): Query<ReportQuery>,
) -> Result<Response, Problem> {
    let week = week_of(&state, query.week.as_deref())?;
    let pool = state.db.pool();
    let audience = audience_of(
        pool,
        caller.holds(VIEW),
        caller.holds(VIEW_PEOPLE),
        caller.user().as_uuid(),
        query.batch,
    )
    .await?;
    let (content_type, extension) = match query.format.as_deref().unwrap_or("xlsx") {
        "xlsx" => (XLSX, "xlsx"),
        "pdf" => (PDF, "pdf"),
        other => {
            return Err(invalid(format!(
                "The format {other:?} is not offered; choose xlsx or pdf."
            )));
        }
    };
    let built = build(pool, &audience, week)
        .await
        .map_err(|error| unavailable(&error))?;
    let bytes = if extension == "pdf" {
        built.pdf
    } else {
        built.xlsx
    };
    Ok((
        [
            (header::CONTENT_TYPE, content_type.to_owned()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"weekly-report-{week}.{extension}\""),
            ),
        ],
        bytes,
    )
        .into_response())
}

pub(crate) async fn options(
    State(state): State<PluginState>,
    caller: Caller,
) -> Result<Json<ReportOptions>, Problem> {
    let pool = state.db.pool();
    let whole_studio = caller.holds(VIEW);
    let user = caller.user().as_uuid();
    let batches = if whole_studio {
        all_batches(pool).await
    } else {
        taught_batches(pool, user).await
    }
    .map_err(|error| unavailable(&error))?;
    let subscribed = subscribed(pool, user)
        .await
        .map_err(|error| unavailable(&error))?;
    Ok(Json(ReportOptions {
        whole_studio,
        batches,
        week: week_of(&state, None)?.to_string(),
        subscribed,
    }))
}

async fn subscribed(pool: &PgPool, user: Uuid) -> Result<bool, sqlx::Error> {
    sqlx::query_scalar(
        "SELECT EXISTS (SELECT 1 FROM insights_report_subscribers WHERE user_id = $1)",
    )
    .bind(user)
    .fetch_one(pool)
    .await
}

pub(crate) async fn set_mail(
    State(state): State<PluginState>,
    caller: Caller,
    Json(choice): Json<ReportMail>,
) -> Result<Json<ReportMail>, Problem> {
    let user = caller.user().as_uuid();
    let saved = if choice.subscribed {
        sqlx::query(
            "INSERT INTO insights_report_subscribers (user_id, subscribed_at) VALUES ($1, $2)
             ON CONFLICT (user_id) DO NOTHING",
        )
        .bind(user)
        .bind(state.clock.now())
        .execute(state.db.pool())
        .await
    } else {
        sqlx::query("DELETE FROM insights_report_subscribers WHERE user_id = $1")
            .bind(user)
            .execute(state.db.pool())
            .await
    };
    saved.map_err(|error| unavailable(&error))?;
    Ok(Json(choice))
}

#[derive(FromRow)]
struct Subscriber {
    user_id: Uuid,
    whole_studio: bool,
    named: bool,
}

pub(crate) async fn mail(state: &PluginState, week: &str) -> Result<(), InsightsError> {
    let week = Date::parse(week, &Iso8601::DATE)
        .map_err(|error| InsightsError::Invalid(error.to_string()))?;
    let pool = state.db.pool();
    let subscribers: Vec<Subscriber> = sqlx::query_as(
        "SELECT s.user_id,
                EXISTS (SELECT 1 FROM role_assignments a JOIN role_permissions p ON p.role_id = a.role_id
                        WHERE a.user_id = s.user_id AND a.scope = 'global' AND p.permission = $1) AS whole_studio,
                EXISTS (SELECT 1 FROM role_assignments a JOIN role_permissions p ON p.role_id = a.role_id
                        WHERE a.user_id = s.user_id AND a.scope = 'global' AND p.permission = $2) AS named
         FROM insights_report_subscribers s JOIN users u ON u.id = s.user_id
         WHERE u.disabled_at IS NULL
         ORDER BY s.user_id",
    )
    .bind(VIEW.name())
    .bind(VIEW_PEOPLE.name())
    .fetch_all(pool)
    .await?;
    for subscriber in subscribers {
        let Ok(audience) = audience_of(
            pool,
            subscriber.whole_studio,
            subscriber.named,
            subscriber.user_id,
            None,
        )
        .await
        else {
            continue;
        };
        let built = build(pool, &audience, week).await?;
        let scope = match &audience.reach {
            Reach::Studio => "the whole studio".to_owned(),
            Reach::Batches(_) => "your batches".to_owned(),
        };
        state.publish(&NotificationWithFiles {
            request: NotificationRequested {
                recipient: UserId::from_uuid(subscriber.user_id),
                topic: TOPIC,
                reference: week.to_string(),
                facts: BTreeMap::from([("week", week.to_string()), ("scope", scope)]),
            },
            files: vec![
                AttachedFile {
                    file_name: format!("weekly-report-{week}.xlsx"),
                    content_type: XLSX.to_owned(),
                    bytes: built.xlsx,
                },
                AttachedFile {
                    file_name: format!("weekly-report-{week}.pdf"),
                    content_type: PDF.to_owned(),
                    bytes: built.pdf,
                },
            ],
        });
    }
    Ok(())
}
