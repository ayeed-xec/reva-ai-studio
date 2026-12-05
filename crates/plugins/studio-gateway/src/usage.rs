mod store;

use serde::Serialize;
use sqlx::{FromRow, PgPool};
use studio_plugin::{PluginState, UserId};
use time::{Date, OffsetDateTime};
use uuid::Uuid;

use crate::budget::{self, Measure, Period, ScopeKind, Windows, effective, enforcing, resets_at};
use crate::domain::Source;
use crate::error::GatewayError;

pub use store::{in_batches, recent_requests};

use self::store::{Bound, Grouping};

const MAX_RANGE_DAYS: i64 = 731;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Visible {
    All,
    Batches(Vec<Uuid>),
    Person(Uuid),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Bucket {
    Day,
    Week,
    Month,
}

impl Bucket {
    pub fn parse(value: Option<&str>) -> Result<Self, GatewayError> {
        match value {
            None | Some("day") => Ok(Self::Day),
            Some("week") => Ok(Self::Week),
            Some("month") => Ok(Self::Month),
            Some(other) => Err(GatewayError::InvalidRequest(format!(
                "Group by day, week or month; {other:?} is not one of them."
            ))),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Day => "day",
            Self::Week => "week",
            Self::Month => "month",
        }
    }
}

#[derive(Clone, Debug, Default)]
pub struct Filter {
    pub from: Option<Date>,
    pub to: Option<Date>,
    pub source: Option<Source>,
    pub model: Option<String>,
    pub lab: Option<String>,
    pub role: Option<String>,
    pub batch: Option<Uuid>,
    pub user: Option<Uuid>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, FromRow)]
pub struct Totals {
    pub requests: i64,
    pub refused: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, FromRow)]
pub struct Slice {
    pub key: String,
    pub label: String,
    pub requests: i64,
    pub refused: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, FromRow)]
pub struct Point {
    pub start: String,
    pub requests: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Report {
    pub scope: &'static str,
    pub from: String,
    pub to: String,
    pub bucket: &'static str,
    pub totals: Totals,
    pub series: Vec<Point>,
    pub by_source: Vec<Slice>,
    pub by_model: Vec<Slice>,
    pub by_lab: Vec<Slice>,
    pub by_role: Vec<Slice>,
    pub by_batch: Vec<Slice>,
    pub top_people: Vec<Slice>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, FromRow)]
pub struct Request {
    #[serde(with = "time::serde::rfc3339")]
    pub at: OffsetDateTime,
    pub source: String,
    pub model: String,
    pub lab_id: Option<String>,
    pub outcome: String,
    pub input_tokens: i32,
    pub output_tokens: i32,
    pub duration_ms: i32,
}

#[derive(Clone, Debug, PartialEq, Eq, FromRow)]
pub struct ExportRow {
    pub day: Date,
    pub user_id: Uuid,
    pub name: Option<String>,
    pub role: Option<String>,
    pub source: String,
    pub model: String,
    pub lab_id: String,
    pub requests: i64,
    pub refused: i64,
    pub input_tokens: i64,
    pub output_tokens: i64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BudgetStatus {
    pub period: Period,
    pub measure: Measure,
    pub set_for: ScopeKind,
    pub limit_tokens: Option<i64>,
    pub top_up_tokens: i64,
    pub used_tokens: i64,
    pub remaining_tokens: Option<i64>,
    pub percent_used: Option<i64>,
    pub warn_percent: i16,
    pub lifted: bool,
    #[serde(with = "time::serde::rfc3339")]
    pub resets_at: OffsetDateTime,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct MyUsage {
    pub today: Totals,
    pub this_month: Totals,
    pub days: Vec<Point>,
    pub by_model: Vec<Slice>,
    pub by_source: Vec<Slice>,
    pub budgets: Vec<BudgetStatus>,
    pub enforced: bool,
}

pub fn range(filter: &Filter, now: OffsetDateTime) -> Result<(Date, Date), GatewayError> {
    let to = filter.to.unwrap_or_else(|| budget::ist_day(now));
    let from = filter
        .from
        .unwrap_or_else(|| to.saturating_sub(time::Duration::days(29)));
    if from > to {
        return Err(GatewayError::InvalidRequest(
            "The start date is after the end date. Choose a start on or before the end.".to_owned(),
        ));
    }
    if (to - from).whole_days() > MAX_RANGE_DAYS {
        return Err(GatewayError::InvalidRequest(
            "Choose a range of at most two years.".to_owned(),
        ));
    }
    Ok((from, to))
}

fn bound(filter: Filter, visible: Visible, now: OffsetDateTime) -> Result<Bound, GatewayError> {
    let (from, to) = range(&filter, now)?;
    Ok(Bound {
        from,
        to,
        filter,
        visible,
    })
}

pub async fn report(
    pool: &PgPool,
    filter: Filter,
    bucket: Bucket,
    visible: Visible,
    now: OffsetDateTime,
) -> Result<Report, GatewayError> {
    let scope = match &visible {
        Visible::All => "everyone",
        Visible::Batches(batches) if batches.is_empty() => "no_batches",
        Visible::Batches(_) => "batches",
        Visible::Person(_) => "own",
    };
    let bound = bound(filter, visible, now)?;
    let mut by_source = store::slices(pool, &bound, Grouping::Source).await?;
    for row in &mut by_source {
        if let Some(source) = Source::ALL.iter().find(|source| source.key() == row.key) {
            source.label().clone_into(&mut row.label);
        }
    }
    Ok(Report {
        scope,
        from: bound.from.to_string(),
        to: bound.to.to_string(),
        bucket: bucket.name(),
        totals: store::totals(pool, &bound).await?,
        series: store::series(pool, &bound, bucket).await?,
        by_source,
        by_model: store::slices(pool, &bound, Grouping::Model).await?,
        by_lab: store::slices(pool, &bound, Grouping::Lab).await?,
        by_role: store::slices(pool, &bound, Grouping::Role).await?,
        by_batch: store::slices(pool, &bound, Grouping::Batch).await?,
        top_people: store::slices(pool, &bound, Grouping::Person).await?,
    })
}

pub async fn export(
    pool: &PgPool,
    filter: Filter,
    visible: Visible,
    now: OffsetDateTime,
) -> Result<Vec<ExportRow>, GatewayError> {
    store::export(pool, &bound(filter, visible, now)?).await
}

pub async fn budget_status(
    pool: &PgPool,
    user: UserId,
    now: OffsetDateTime,
) -> Result<Vec<BudgetStatus>, GatewayError> {
    let rules = budget::store::rules_for(pool, user).await?;
    let windows = Windows::at(now);
    let mut statuses = Vec::new();
    for period in Period::BOTH {
        let Some(rule) = effective(&rules, period) else {
            continue;
        };
        let spend = budget::store::spend_of(pool, user, period, windows.starts_on(period)).await?;
        let consumed = spend.used(rule.measure);
        let limit = rule.limit.map(|limit| limit.saturating_add(spend.top_up));
        statuses.push(BudgetStatus {
            period,
            measure: rule.measure,
            set_for: rule.scope,
            limit_tokens: rule.limit,
            top_up_tokens: spend.top_up,
            used_tokens: consumed,
            remaining_tokens: limit.map(|limit| limit.saturating_sub(consumed).max(0)),
            percent_used: limit.map(|limit| consumed.saturating_mul(100) / limit.max(1)),
            warn_percent: rule.warn_percent,
            lifted: spend.lifted,
            resets_at: resets_at(period, now),
        });
    }
    Ok(statuses)
}

pub async fn mine(state: &PluginState, user: UserId) -> Result<MyUsage, GatewayError> {
    let pool = state.db.pool();
    let now = state.clock.now();
    let windows = Windows::at(now);
    let person = Visible::Person(user.as_uuid());
    let today = Bound {
        from: windows.day,
        to: windows.day,
        filter: Filter::default(),
        visible: person.clone(),
    };
    let month = Filter {
        from: Some(windows.month),
        to: Some(windows.day),
        ..Filter::default()
    };
    let report = report(pool, month, Bucket::Day, person, now).await?;
    Ok(MyUsage {
        today: store::totals(pool, &today).await?,
        this_month: report.totals,
        days: report.series,
        by_model: report.by_model,
        by_source: report.by_source,
        budgets: budget_status(pool, user, now).await?,
        enforced: enforcing(state),
    })
}
