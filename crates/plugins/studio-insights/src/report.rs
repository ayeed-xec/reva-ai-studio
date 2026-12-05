use std::collections::BTreeMap;

use axum::Json;
use axum::extract::{Query, State};
use axum::http::StatusCode;
use serde::{Deserialize, Serialize};
use studio_plugin::{Caller, PluginState, Problem};
use time::OffsetDateTime;

use crate::filter::{Filter, FilterQuery, ROLES};
use crate::store::{
    self, AttachmentUse, ClassEngagement, Cohort, DayPoint, GradeWeek, HourCount, LabTotals,
    LabUse, ModelUse, PersonRow, SubjectChat, Summary, Teaching, Totals, WeekRetention,
};
use crate::{VIEW_PEOPLE, refresh};

const TOP_LIMIT: i64 = 50;

pub(crate) fn unavailable(error: &dyn std::fmt::Display) -> Problem {
    tracing::error!(%error, "the insights figures could not be read");
    Problem::new(
        StatusCode::SERVICE_UNAVAILABLE,
        "insights_unavailable",
        "The insights figures could not be read. Try again in a minute; if it keeps failing, tell the platform administrator.",
    )
}

#[derive(Serialize)]
pub(crate) struct Person {
    key: String,
    name: Option<String>,
    email: Option<String>,
    role: String,
    departments: Option<String>,
    cohorts: Option<String>,
}

fn person(row: PersonRow, named: bool) -> Person {
    Person {
        key: row.pseudonym,
        name: named.then_some(row.display_name),
        email: if named { row.email } else { None },
        role: row.role,
        departments: row.departments,
        cohorts: row.cohorts,
    }
}

fn named(caller: &Caller) -> bool {
    caller.holds(VIEW_PEOPLE)
}

fn scope(state: &PluginState, query: &FilterQuery) -> Result<Filter, Problem> {
    query.filter(state.clock.now())
}

fn rfc3339(at: Option<OffsetDateTime>) -> Option<String> {
    at.and_then(|at| {
        at.format(&time::format_description::well_known::Rfc3339)
            .ok()
    })
}

#[derive(Serialize)]
pub(crate) struct Filters {
    refreshed_at: Option<String>,
    names_shown: bool,
    roles: [&'static str; 5],
    cohorts: Vec<Cohort>,
    departments: Vec<String>,
    models: Vec<String>,
}

pub(crate) async fn filters(
    State(state): State<PluginState>,
    caller: Caller,
) -> Result<Json<Filters>, Problem> {
    refresh::keep_refreshing(&state)
        .await
        .map_err(|error| unavailable(&error))?;
    let pool = state.db.pool();
    let (refreshed_at, cohorts, departments, models) = futures::try_join!(
        store::refreshed_at(pool),
        store::cohorts(pool),
        store::departments(pool),
        store::models(pool),
    )
    .map_err(|error| unavailable(&error))?;
    Ok(Json(Filters {
        refreshed_at: rfc3339(refreshed_at),
        names_shown: named(&caller),
        roles: ROLES,
        cohorts,
        departments,
        models,
    }))
}

#[derive(Serialize)]
pub(crate) struct Overview {
    from: String,
    to: String,
    totals: Totals,
    series: Vec<DayPoint>,
    retention: Vec<WeekRetention>,
}

pub(crate) async fn overview(
    State(state): State<PluginState>,
    Query(query): Query<FilterQuery>,
) -> Result<Json<Overview>, Problem> {
    let filter = scope(&state, &query)?;
    let pool = state.db.pool();
    let (totals, series, retention) = futures::try_join!(
        store::totals(pool, &filter),
        store::series(pool, &filter),
        store::retention(pool, &filter),
    )
    .map_err(|error| unavailable(&error))?;
    Ok(Json(Overview {
        from: filter.from.to_string(),
        to: filter.to.to_string(),
        totals,
        series,
        retention,
    }))
}

#[derive(Deserialize, Clone, Copy, Default, Serialize, PartialEq, Eq, Debug)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Ranking {
    #[default]
    ChatTurns,
    Tokens,
    GpuHours,
    LabsCompleted,
    FinetuneRuns,
}

impl Ranking {
    fn column(self) -> &'static str {
        match self {
            Self::ChatTurns => "ai.chat_turns",
            Self::Tokens => "ai.tokens",
            Self::GpuHours => "rest.gpu_hours",
            Self::LabsCompleted => "rest.labs_completed",
            Self::FinetuneRuns => "rest.finetune_runs",
        }
    }
}

#[derive(Deserialize)]
pub(crate) struct RankingQuery {
    #[serde(default)]
    by: Ranking,
}

#[derive(Serialize)]
pub(crate) struct TopUser {
    person: Person,
    chat_turns: i64,
    tokens: i64,
    gpu_hours: f64,
    labs_completed: i64,
    finetune_runs: i64,
}

#[derive(Serialize)]
pub(crate) struct TopUsers {
    by: Ranking,
    rows: Vec<TopUser>,
}

pub(crate) async fn top_users(
    State(state): State<PluginState>,
    caller: Caller,
    Query(query): Query<FilterQuery>,
    Query(ranking): Query<RankingQuery>,
) -> Result<Json<TopUsers>, Problem> {
    let filter = scope(&state, &query)?;
    let named = named(&caller);
    let rows = store::top_users(state.db.pool(), &filter, ranking.by.column(), TOP_LIMIT)
        .await
        .map_err(|error| unavailable(&error))?;
    Ok(Json(TopUsers {
        by: ranking.by,
        rows: rows
            .into_iter()
            .map(|row| TopUser {
                person: person(row.person, named),
                chat_turns: row.chat_turns,
                tokens: row.tokens,
                gpu_hours: row.gpu_hours,
                labs_completed: row.labs_completed,
                finetune_runs: row.finetune_runs,
            })
            .collect(),
    }))
}

#[derive(Serialize)]
pub(crate) struct Students {
    totals: LabTotals,
    labs: Vec<LabUse>,
    chat_by_department: Vec<SubjectChat>,
    teaching: Teaching,
    grades: Vec<GradeWeek>,
}

pub(crate) async fn students(
    State(state): State<PluginState>,
    Query(query): Query<FilterQuery>,
) -> Result<Json<Students>, Problem> {
    let filter = scope(&state, &query)?.of_role("student");
    let pool = state.db.pool();
    let (totals, labs, chat_by_department, teaching, grades) = futures::try_join!(
        store::lab_totals(pool, &filter),
        store::labs(pool, &filter),
        store::chat_by_department(pool, &filter),
        store::teaching(pool, &filter),
        store::grades(pool, &filter),
    )
    .map_err(|error| unavailable(&error))?;
    Ok(Json(Students {
        totals,
        labs,
        chat_by_department,
        teaching,
        grades,
    }))
}

#[derive(Serialize)]
pub(crate) struct FacultyMember {
    person: Person,
    labs_authored: i64,
    lab_edits: i64,
    assignments: i64,
    class_slots: i64,
    class_hours: f64,
}

#[derive(Serialize)]
pub(crate) struct Faculty {
    rows: Vec<FacultyMember>,
    classes: Vec<ClassEngagement>,
}

pub(crate) async fn faculty(
    State(state): State<PluginState>,
    caller: Caller,
    Query(query): Query<FilterQuery>,
) -> Result<Json<Faculty>, Problem> {
    let filter = scope(&state, &query)?.of_role("faculty");
    let named = named(&caller);
    let pool = state.db.pool();
    let (rows, classes) =
        futures::try_join!(store::faculty(pool, &filter), store::classes(pool, &filter))
            .map_err(|error| unavailable(&error))?;
    Ok(Json(Faculty {
        rows: rows
            .into_iter()
            .map(|row| FacultyMember {
                person: person(row.person, named),
                labs_authored: row.labs_authored,
                lab_edits: row.lab_edits,
                assignments: row.assignments,
                class_slots: row.class_slots,
                class_hours: row.class_hours,
            })
            .collect(),
        classes,
    }))
}

#[derive(Serialize)]
pub(crate) struct Researcher {
    person: Person,
    gpu_hours: f64,
    bookings: i64,
    finetune_runs: i64,
    finetune_succeeded: i64,
    finetune_failed: i64,
    datasets: i64,
    requests: i64,
}

#[derive(Serialize)]
pub(crate) struct Researchers {
    rows: Vec<Researcher>,
    models: Vec<ModelUse>,
}

pub(crate) async fn researchers(
    State(state): State<PluginState>,
    caller: Caller,
    Query(query): Query<FilterQuery>,
) -> Result<Json<Researchers>, Problem> {
    let filter = scope(&state, &query)?.of_role("researcher");
    let named = named(&caller);
    let pool = state.db.pool();
    let (rows, models) = futures::try_join!(
        store::researchers(pool, &filter),
        store::model_use(pool, &filter)
    )
    .map_err(|error| unavailable(&error))?;
    Ok(Json(Researchers {
        rows: rows
            .into_iter()
            .map(|row| Researcher {
                person: person(row.person, named),
                gpu_hours: row.gpu_hours,
                bookings: row.bookings,
                finetune_runs: row.finetune_runs,
                finetune_succeeded: row.finetune_succeeded,
                finetune_failed: row.finetune_failed,
                datasets: row.datasets,
                requests: row.requests,
            })
            .collect(),
        models,
    }))
}

#[derive(Serialize)]
pub(crate) struct ModelReport {
    #[serde(flatten)]
    pub(crate) usage: ModelUse,
    pub(crate) p50_ms: Option<f64>,
    pub(crate) p95_ms: Option<f64>,
}

#[derive(Serialize)]
pub(crate) struct AiUsage {
    models: Vec<ModelReport>,
    peak_hours: Vec<HourCount>,
    attachments: Vec<AttachmentUse>,
}

pub(crate) fn percentile(counts: &[f64], share: f64) -> Option<f64> {
    let total: f64 = counts.iter().sum();
    if total <= 0.0 {
        return None;
    }
    let target = share * total;
    let mut seen = 0.0;
    for (bucket, &count) in counts.iter().enumerate() {
        if count > 0.0 && seen + count >= target {
            let low = bucket
                .checked_sub(1)
                .and_then(|below| store::LATENCY_BOUNDS_MS.get(below))
                .map_or(0.0, |bound| f64::from(*bound));
            return Some(match store::LATENCY_BOUNDS_MS.get(bucket) {
                Some(high) => low + (f64::from(*high) - low) * (target - seen) / count,
                None => low,
            });
        }
        seen += count;
    }
    None
}

pub(crate) async fn model_reports(
    pool: &sqlx::PgPool,
    filter: &Filter,
) -> Result<Vec<ModelReport>, sqlx::Error> {
    let (models, latency) =
        futures::try_join!(store::model_use(pool, filter), store::latency(pool, filter))?;
    let mut histograms: BTreeMap<String, Vec<f64>> = BTreeMap::new();
    for count in latency {
        let buckets = histograms
            .entry(count.model)
            .or_insert_with(|| vec![0.0; store::LATENCY_BOUNDS_MS.len() + 1]);
        if let Some(slot) = usize::try_from(count.bucket)
            .ok()
            .and_then(|bucket| buckets.get_mut(bucket))
        {
            *slot += count.requests;
        }
    }
    Ok(models
        .into_iter()
        .map(|usage| {
            let counts = histograms.get(&usage.model).map_or(&[][..], Vec::as_slice);
            ModelReport {
                p50_ms: percentile(counts, 0.5),
                p95_ms: percentile(counts, 0.95),
                usage,
            }
        })
        .collect())
}

pub(crate) async fn ai(
    State(state): State<PluginState>,
    Query(query): Query<FilterQuery>,
) -> Result<Json<AiUsage>, Problem> {
    let filter = scope(&state, &query)?;
    let pool = state.db.pool();
    let (models, peak_hours, attachments) = futures::try_join!(
        model_reports(pool, &filter),
        store::peak_hours(pool, &filter),
        store::attachments(pool, &filter),
    )
    .map_err(|error| unavailable(&error))?;
    Ok(Json(AiUsage {
        models,
        peak_hours,
        attachments,
    }))
}

#[derive(Serialize)]
pub(crate) struct Summaries {
    summaries: Vec<Summary>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SummaryMail {
    subscribed: bool,
}

pub(crate) async fn summary_mail(
    State(state): State<PluginState>,
    caller: Caller,
) -> Result<Json<SummaryMail>, Problem> {
    store::subscribed(state.db.pool(), caller.user().as_uuid())
        .await
        .map(|subscribed| Json(SummaryMail { subscribed }))
        .map_err(|error| unavailable(&error))
}

pub(crate) async fn set_summary_mail(
    State(state): State<PluginState>,
    caller: Caller,
    Json(choice): Json<SummaryMail>,
) -> Result<Json<SummaryMail>, Problem> {
    let user = caller.user().as_uuid();
    let saved = if choice.subscribed {
        store::subscribe(state.db.pool(), user, state.clock.now()).await
    } else {
        store::unsubscribe(state.db.pool(), user).await
    };
    saved.map_err(|error| unavailable(&error))?;
    Ok(Json(choice))
}

pub(crate) async fn summaries(
    State(state): State<PluginState>,
) -> Result<Json<Summaries>, Problem> {
    store::summaries(state.db.pool())
        .await
        .map(|summaries| Json(Summaries { summaries }))
        .map_err(|error| unavailable(&error))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percentiles_interpolate_inside_the_latency_bucket() {
        let mut counts = vec![0.0; store::LATENCY_BOUNDS_MS.len() + 1];
        counts[0] = 50.0;
        counts[2] = 50.0;
        assert_eq!(percentile(&counts, 0.5), Some(250.0));
        assert_eq!(percentile(&counts, 0.95), Some(950.0));
        assert_eq!(percentile(&[], 0.5), None);
        let mut slow = vec![0.0; store::LATENCY_BOUNDS_MS.len() + 1];
        slow[store::LATENCY_BOUNDS_MS.len()] = 3.0;
        assert_eq!(percentile(&slow, 0.95), Some(120_000.0));
    }

    #[test]
    fn people_are_named_only_for_those_allowed_to_see_names() -> Result<(), serde_json::Error> {
        let row = || PersonRow {
            pseudonym: "P-1A2B3C4D5E".to_owned(),
            display_name: "Asha R".to_owned(),
            email: Some("asha@reva.edu.in".to_owned()),
            role: "student".to_owned(),
            departments: Some("BTech CSE".to_owned()),
            cohorts: None,
        };
        let hidden = serde_json::to_value(person(row(), false))?;
        let shown = serde_json::to_value(person(row(), true))?;
        assert_eq!(hidden["key"], "P-1A2B3C4D5E");
        assert_eq!(hidden["name"], serde_json::Value::Null);
        assert_eq!(hidden["email"], serde_json::Value::Null);
        assert!(!hidden.to_string().contains("Asha"));
        assert_eq!(shown["name"], "Asha R");
        assert_eq!(shown["email"], "asha@reva.edu.in");
        Ok(())
    }
}
