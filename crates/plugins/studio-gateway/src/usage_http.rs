use axum::Json;
use axum::extract::{Path, Query, State};
use axum::http::header;
use axum::response::{IntoResponse, Response};
use serde::{Deserialize, Serialize};
use studio_plugin::{Caller, PluginState, Problem, Reach, Scope, UserId};
use time::Date;
use time::format_description::well_known::Iso8601;
use uuid::Uuid;

use crate::domain::Source;
use crate::error::GatewayError;
use crate::usage::{self, Bucket, BudgetStatus, Filter, MyUsage, Report, Request, Visible};
use crate::{CONFIGURE, VIEW_BATCH_USAGE};

#[derive(Deserialize, Default)]
pub struct ReportQuery {
    from: Option<String>,
    to: Option<String>,
    bucket: Option<String>,
    source: Option<Source>,
    model: Option<String>,
    lab: Option<String>,
    role: Option<String>,
    batch: Option<Uuid>,
    user: Option<Uuid>,
}

#[derive(Serialize)]
pub struct PersonUsage {
    user_id: Uuid,
    report: Report,
    recent: Vec<Request>,
    budgets: Vec<BudgetStatus>,
}

fn date(value: Option<&str>, name: &str) -> Result<Option<Date>, GatewayError> {
    match value.map(str::trim).filter(|value| !value.is_empty()) {
        None => Ok(None),
        Some(value) => Date::parse(value, &Iso8601::DATE).map(Some).map_err(|_| {
            GatewayError::InvalidRequest(format!(
                "The {name} date {value:?} is not a date; use the form 2026-12-31."
            ))
        }),
    }
}

fn blank(value: Option<String>) -> Option<String> {
    value.filter(|value| !value.trim().is_empty())
}

impl ReportQuery {
    fn filter(self) -> Result<(Filter, Bucket), GatewayError> {
        let bucket = Bucket::parse(self.bucket.as_deref())?;
        Ok((
            Filter {
                from: date(self.from.as_deref(), "start")?,
                to: date(self.to.as_deref(), "end")?,
                source: self.source,
                model: blank(self.model),
                lab: blank(self.lab),
                role: blank(self.role),
                batch: self.batch,
                user: self.user,
            },
            bucket,
        ))
    }
}

pub fn visible(caller: &Caller) -> Visible {
    if caller.holds(CONFIGURE) {
        return Visible::All;
    }
    match caller.reach(VIEW_BATCH_USAGE) {
        Some(Reach::Everywhere) => Visible::All,
        Some(Reach::Within(scopes)) => Visible::Batches(
            scopes
                .iter()
                .filter_map(|scope| match scope {
                    Scope::Batch(id) => Some(*id),
                    Scope::Lab(_) => None,
                })
                .collect(),
        ),
        None => Visible::Person(caller.user().as_uuid()),
    }
}

pub async fn mine(
    State(state): State<PluginState>,
    caller: Caller,
) -> Result<Json<MyUsage>, Problem> {
    Ok(Json(usage::mine(&state, caller.user()).await?))
}

pub async fn report(
    State(state): State<PluginState>,
    caller: Caller,
    Query(query): Query<ReportQuery>,
) -> Result<Json<Report>, Problem> {
    let (filter, bucket) = query.filter()?;
    Ok(Json(
        usage::report(
            state.db.pool(),
            filter,
            bucket,
            visible(&caller),
            state.clock.now(),
        )
        .await?,
    ))
}

pub async fn person(
    State(state): State<PluginState>,
    caller: Caller,
    Path(user): Path<Uuid>,
    Query(query): Query<ReportQuery>,
) -> Result<Json<PersonUsage>, Problem> {
    let pool = state.db.pool();
    let seen = match visible(&caller) {
        Visible::All => true,
        Visible::Batches(batches) => {
            user == caller.user().as_uuid() || usage::in_batches(pool, user, &batches).await?
        }
        Visible::Person(own) => own == user,
    };
    if !seen {
        return Err(GatewayError::Forbidden(
            "You can see usage for yourself and for the batches you teach only.".to_owned(),
        )
        .into());
    }
    let (mut filter, bucket) = query.filter()?;
    filter.user = Some(user);
    let now = state.clock.now();
    let (from, to) = usage::range(&filter, now)?;
    Ok(Json(PersonUsage {
        user_id: user,
        report: usage::report(pool, filter, bucket, Visible::All, now).await?,
        recent: usage::recent_requests(pool, user, from, to).await?,
        budgets: usage::budget_status(pool, UserId::from_uuid(user), now).await?,
    }))
}

pub async fn export(
    State(state): State<PluginState>,
    caller: Caller,
    Query(query): Query<ReportQuery>,
) -> Result<Response, Problem> {
    let (filter, _) = query.filter()?;
    let now = state.clock.now();
    let (from, to) = usage::range(&filter, now)?;
    let rows = usage::export(state.db.pool(), filter, visible(&caller), now).await?;
    let mut writer = csv::Writer::from_writer(Vec::new());
    let unwritable = |error: &dyn std::fmt::Display| {
        GatewayError::InvalidRequest(format!("The CSV file could not be made: {error}."))
    };
    writer
        .write_record([
            "day",
            "person_id",
            "name",
            "role",
            "source",
            "model",
            "lab",
            "requests",
            "refused",
            "input_tokens",
            "output_tokens",
        ])
        .map_err(|error| unwritable(&error))?;
    for row in rows {
        writer
            .write_record([
                row.day.to_string(),
                row.user_id.to_string(),
                row.name.unwrap_or_default(),
                row.role.unwrap_or_default(),
                row.source,
                row.model,
                row.lab_id,
                row.requests.to_string(),
                row.refused.to_string(),
                row.input_tokens.to_string(),
                row.output_tokens.to_string(),
            ])
            .map_err(|error| unwritable(&error))?;
    }
    let body = writer
        .into_inner()
        .map_err(|error| unwritable(&error.error()))?;
    Ok((
        [
            (header::CONTENT_TYPE, "text/csv; charset=utf-8".to_owned()),
            (
                header::CONTENT_DISPOSITION,
                format!("attachment; filename=\"token-usage-{from}-to-{to}.csv\""),
            ),
        ],
        body,
    )
        .into_response())
}
