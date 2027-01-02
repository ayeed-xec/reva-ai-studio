mod pdf;
mod xlsx;

use std::collections::BTreeMap;

use axum::extract::{Query, State};
use axum::http::{StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use serde::{Deserialize, Serialize};
use sqlx::PgPool;
use studio_plugin::events::{AttachedFile, NotificationRequested, NotificationWithFiles};
use studio_plugin::{Caller, PluginState, Problem, UserId};
use time::format_description::well_known::Iso8601;
use time::{Date, Duration};
use uuid::Uuid;

use crate::analytics::{self, Records};
use crate::filter::IST;
use crate::refresh::InsightsError;
use crate::report::unavailable;
use crate::store::{self, BatchChoice, PersonWeek};
use crate::summary::last_full_week;
use crate::{VIEW, VIEW_PEOPLE, WEEKLY_REPORT};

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
    pub(crate) named_batches: Vec<Uuid>,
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

pub(crate) async fn audience_of(
    records: &Records,
    whole_studio: bool,
    named: bool,
    user: Uuid,
    batch: Option<Uuid>,
) -> Result<Audience, Problem> {
    let taught: Vec<Uuid> = if whole_studio && named {
        Vec::new()
    } else {
        records
            .batches(Some(user))
            .await
            .map_err(|error| unavailable(&error))?
            .into_iter()
            .map(|choice| choice.id)
            .collect()
    };
    if whole_studio {
        return Ok(Audience {
            reach: batch.map_or(Reach::Studio, |batch| Reach::Batches(vec![batch])),
            named,
            named_batches: taught,
        });
    }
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
        named_batches: reach.clone(),
        reach: Reach::Batches(reach),
        named: true,
    })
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
        text(if named || person.named_here {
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

fn percent(share: Option<f64>) -> Cell {
    share.map_or_else(
        || text(""),
        |share| Cell::Number((share * 1000.0).round() / 10.0),
    )
}

fn number(value: u32) -> Cell {
    Cell::Number(f64::from(value))
}

pub(crate) fn attendance_sheets(
    figures: &analytics::Figures,
    named: bool,
    named_batches: &[Uuid],
) -> Vec<Sheet> {
    let mut sheets = vec![Sheet {
        name: "Lab attendance".to_owned(),
        columns: vec![
            "Batch",
            "Lab sessions",
            "Marks",
            "Completed",
            "Present",
            "Joined only",
            "Absent",
            "Attendance rate %",
            "Completion rate %",
            "Corrected by mentor",
        ],
        rows: figures
            .batches
            .iter()
            .map(|batch| {
                vec![
                    text(batch.name.clone()),
                    number(batch.counts.sessions),
                    number(batch.counts.marks),
                    number(batch.counts.completed),
                    number(batch.counts.present),
                    number(batch.counts.joined),
                    number(batch.counts.absent),
                    percent(batch.counts.attendance_rate),
                    percent(batch.counts.completion_rate),
                    number(batch.counts.corrected),
                ]
            })
            .collect(),
    }];
    if named || !named_batches.is_empty() {
        sheets.push(Sheet {
            name: "Attendance by student".to_owned(),
            columns: vec![
                "Student",
                "Roll number",
                "Batch",
                "Lab sessions",
                "Completed",
                "Present",
                "Joined only",
                "Absent",
                "Attendance rate %",
                "Corrected by mentor",
            ],
            rows: figures
                .students
                .iter()
                .filter(|student| named || named_batches.contains(&student.batch_id))
                .map(|student| {
                    vec![
                        text(student.name.clone()),
                        text(student.roll_number.clone().unwrap_or_default()),
                        text(student.batch_name.clone()),
                        number(student.counts.sessions),
                        number(student.counts.completed),
                        number(student.counts.present),
                        number(student.counts.joined),
                        number(student.counts.absent),
                        percent(student.counts.attendance_rate),
                        number(student.counts.corrected),
                    ]
                })
                .collect(),
        });
    }
    sheets
}

pub(crate) async fn build(
    pool: &PgPool,
    records: &Records,
    audience: &Audience,
    week: Date,
) -> Result<Built, InsightsError> {
    let batches = match &audience.reach {
        Reach::Studio => None,
        Reach::Batches(batches) => Some(batches.as_slice()),
    };
    let people = store::people_week(pool, batches, &audience.named_batches, week).await?;
    let scope = match &audience.reach {
        Reach::Studio => "the whole studio".to_owned(),
        Reach::Batches(batches) => {
            let names = store::batch_names(pool, batches).await?;
            if names.is_empty() {
                "your batches".to_owned()
            } else {
                names.join(", ")
            }
        }
    };
    let mut sheets = sheets(&people, audience.named, &scope, week);
    let from = analytics::instant(week);
    let (sessions, work) = analytics::gather(
        records.as_ref(),
        &audience.reach,
        from,
        from + Duration::weeks(1),
    )
    .await
    .map_err(|error| InsightsError::Invalid(error.to_string()))?;
    sheets.extend(attendance_sheets(
        &analytics::analyse(&sessions, &work),
        audience.named,
        &audience.named_batches,
    ));
    let title = format!(
        "REVA AI Studio weekly report, week of {}, {scope}",
        studio_plugin::day_text(week)
    );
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
    Extension(records): Extension<Records>,
    caller: Caller,
    Query(query): Query<ReportQuery>,
) -> Result<Response, Problem> {
    let week = week_of(&state, query.week.as_deref())?;
    let pool = state.db.pool();
    let audience = audience_of(
        &records,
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
    let built = build(pool, &records, &audience, week)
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
    Extension(records): Extension<Records>,
    caller: Caller,
) -> Result<Json<ReportOptions>, Problem> {
    let pool = state.db.pool();
    let whole_studio = caller.holds(VIEW);
    let user = caller.user().as_uuid();
    let batches = if whole_studio {
        store::all_batches(pool)
            .await
            .map_err(|error| unavailable(&error))?
    } else {
        records
            .batches(Some(user))
            .await
            .map_err(|error| unavailable(&error))?
            .into_iter()
            .map(|batch| BatchChoice::new(batch.id, batch.name))
            .collect()
    };
    let subscribed = store::report_subscribed(pool, user)
        .await
        .map_err(|error| unavailable(&error))?;
    Ok(Json(ReportOptions {
        whole_studio,
        batches,
        week: week_of(&state, None)?.to_string(),
        subscribed,
    }))
}

pub(crate) async fn set_mail(
    State(state): State<PluginState>,
    caller: Caller,
    Json(choice): Json<ReportMail>,
) -> Result<Json<ReportMail>, Problem> {
    let user = caller.user().as_uuid();
    let saved = if choice.subscribed {
        store::subscribe_report(state.db.pool(), user, state.clock.now()).await
    } else {
        store::unsubscribe_report(state.db.pool(), user).await
    };
    saved.map_err(|error| unavailable(&error))?;
    Ok(Json(choice))
}

pub(crate) async fn mail(
    state: &PluginState,
    records: &Records,
    week: &str,
) -> Result<(), InsightsError> {
    let week = Date::parse(week, &Iso8601::DATE)
        .map_err(|error| InsightsError::Invalid(error.to_string()))?;
    let pool = state.db.pool();
    let subscribers = store::report_subscribers(pool).await?;
    for subscriber in subscribers {
        let live = match live_rights(pool, subscriber.user_id, state.clock.now()).await {
            Ok(live) => live,
            Err(error) => {
                tracing::error!(%error, user = %subscriber.user_id, "the rights of one report subscriber could not be read");
                continue;
            }
        };
        let Some(live) = live else {
            if let Err(error) = store::unsubscribe_report(pool, subscriber.user_id).await {
                tracing::error!(%error, user = %subscriber.user_id, "a report subscriber could not be dropped");
            }
            continue;
        };
        let Ok(audience) = audience_of(
            records,
            live.whole_studio,
            live.named,
            subscriber.user_id,
            None,
        )
        .await
        else {
            continue;
        };
        let built = match build(pool, records, &audience, week).await {
            Ok(built) => built,
            Err(error) => {
                tracing::error!(%error, user = %subscriber.user_id, "the weekly report could not be built for one subscriber");
                continue;
            }
        };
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

pub(crate) async fn forget(state: &PluginState, user: UserId) -> Result<(), InsightsError> {
    store::unsubscribe_report(state.db.pool(), user.as_uuid()).await?;
    Ok(())
}

struct LiveRights {
    whole_studio: bool,
    named: bool,
}

async fn live_rights(
    pool: &PgPool,
    user: Uuid,
    now: time::OffsetDateTime,
) -> Result<Option<LiveRights>, InsightsError> {
    let principal = studio_auth::service::principal_of_user(
        pool,
        studio_auth::user::UserId::from_uuid(user),
        now,
    )
    .await
    .map_err(|error| InsightsError::Invalid(error.to_string()))?;
    let Some(principal) = principal else {
        return Ok(None);
    };
    let global = |permission: studio_plugin::Permission| {
        principal
            .grants
            .iter()
            .any(|grant| grant.permission == permission.name() && grant.scope.is_none())
    };
    if !global(WEEKLY_REPORT) {
        return Ok(None);
    }
    Ok(Some(LiveRights {
        whole_studio: global(VIEW),
        named: global(VIEW_PEOPLE),
    }))
}
