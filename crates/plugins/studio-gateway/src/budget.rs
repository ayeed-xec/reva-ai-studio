pub(crate) mod store;

use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use studio_plugin::events::NotificationRequested;
use studio_plugin::{PluginState, PolicyField, UserId};
use time::{Date, Month, OffsetDateTime, PrimitiveDateTime, Time, UtcOffset};

use crate::error::GatewayError;

pub const ENFORCE_BUDGETS: PolicyField = PolicyField::flag(
    "gateway.enforce_budgets",
    "Enforce token budgets",
    "Off: usage is only measured against the token budgets, and nobody is warned or stopped. On: people are warned once at their warning level and stopped when a budget runs out.",
    false,
);

pub const RAW_USAGE_DAYS: PolicyField = PolicyField::number(
    "gateway.raw_usage_days",
    "Keep each model request for",
    "Daily totals are kept for good; the record of each single request is deleted after this many days.",
    (30, 730),
    180,
    "days",
);

pub(crate) const IST: UtcOffset = match UtcOffset::from_hms(5, 30, 0) {
    Ok(offset) => offset,
    Err(_) => UtcOffset::UTC,
};

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize, sqlx::Type,
)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "gateway_budget_period", rename_all = "snake_case")]
pub enum Period {
    Day,
    Month,
}

impl Period {
    pub const BOTH: [Self; 2] = [Self::Day, Self::Month];

    pub fn noun(self) -> &'static str {
        match self {
            Self::Day => "day",
            Self::Month => "month",
        }
    }

    pub fn adjective(self) -> &'static str {
        match self {
            Self::Day => "daily",
            Self::Month => "monthly",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "gateway_budget_measure", rename_all = "snake_case")]
pub enum Measure {
    Input,
    Output,
    Total,
}

impl Measure {
    pub fn of(self, input: i64, output: i64) -> i64 {
        match self {
            Self::Input => input,
            Self::Output => output,
            Self::Total => input.saturating_add(output),
        }
    }

    pub fn noun(self) -> &'static str {
        match self {
            Self::Input => "input",
            Self::Output => "output",
            Self::Total => "total",
        }
    }
}

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, sqlx::Type,
)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "gateway_budget_scope", rename_all = "snake_case")]
pub enum ScopeKind {
    Role,
    Batch,
    Person,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rule {
    pub scope: ScopeKind,
    pub period: Period,
    pub measure: Measure,
    pub limit: Option<i64>,
    pub warn_percent: i16,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Spend {
    pub input: i64,
    pub output: i64,
    pub reserved_input: i64,
    pub reserved_output: i64,
    pub top_up: i64,
    pub lifted: bool,
}

impl Spend {
    pub fn used(&self, measure: Measure) -> i64 {
        measure.of(self.input, self.output)
    }

    fn committed(&self, measure: Measure) -> i64 {
        measure.of(
            self.input.saturating_add(self.reserved_input),
            self.output.saturating_add(self.reserved_output),
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Windows {
    pub day: Date,
    pub month: Date,
}

impl Windows {
    pub fn at(at: OffsetDateTime) -> Self {
        let day = ist_day(at);
        Self {
            day,
            month: day.replace_day(1).unwrap_or(day),
        }
    }

    pub fn starts_on(self, period: Period) -> Date {
        match period {
            Period::Day => self.day,
            Period::Month => self.month,
        }
    }
}

pub fn ist_day(at: OffsetDateTime) -> Date {
    at.to_offset(IST).date()
}

pub fn resets_at(period: Period, at: OffsetDateTime) -> OffsetDateTime {
    let windows = Windows::at(at);
    let next = match period {
        Period::Day => windows.day.next_day(),
        Period::Month => {
            let (year, month) = match windows.month.month() {
                Month::December => (windows.month.year().saturating_add(1), Month::January),
                month => (windows.month.year(), month.next()),
            };
            Date::from_calendar_date(year, month, 1).ok()
        }
    };
    next.map_or(at, |date| {
        PrimitiveDateTime::new(date, Time::MIDNIGHT).assume_offset(IST)
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Allow { output: u32 },
    Stop,
}

pub fn judge(rule: &Rule, spend: &Spend, input: u32, wanted: u32) -> Verdict {
    let Some(limit) = rule.limit else {
        return Verdict::Allow { output: wanted };
    };
    if spend.lifted {
        return Verdict::Allow { output: wanted };
    }
    let limit = limit.saturating_add(spend.top_up);
    let used = spend.committed(rule.measure);
    let input = i64::from(input);
    let remaining = match rule.measure {
        Measure::Input => {
            return if used.saturating_add(input) > limit {
                Verdict::Stop
            } else {
                Verdict::Allow { output: wanted }
            };
        }
        Measure::Output => limit.saturating_sub(used),
        Measure::Total => limit.saturating_sub(used).saturating_sub(input),
    };
    if remaining <= 0 {
        Verdict::Stop
    } else {
        Verdict::Allow {
            output: u32::try_from(remaining).map_or(wanted, |left| left.min(wanted)),
        }
    }
}

pub fn effective(rules: &[Rule], period: Period) -> Option<Rule> {
    let of_period = || rules.iter().filter(move |rule| rule.period == period);
    if let Some(person) = of_period().find(|rule| rule.scope == ScopeKind::Person) {
        return Some(*person);
    }
    let batches: Vec<&Rule> = of_period()
        .filter(|rule| rule.scope == ScopeKind::Batch)
        .collect();
    if !batches.is_empty() {
        return batches
            .iter()
            .find(|rule| rule.limit.is_none())
            .or_else(|| batches.iter().max_by_key(|rule| rule.limit))
            .map(|rule| **rule);
    }
    of_period()
        .find(|rule| rule.scope == ScopeKind::Role)
        .copied()
}

pub fn effective_rules(rules: &[Rule]) -> Vec<Rule> {
    Period::BOTH
        .into_iter()
        .filter_map(|period| effective(rules, period))
        .collect()
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Hold {
    pub input: i64,
    pub output: i64,
    pub rules: Vec<Rule>,
}

impl Hold {
    pub fn reserved(&self, period: Period) -> (i64, i64) {
        if self.rules.iter().any(|rule| rule.period == period) {
            (self.input, self.output)
        } else {
            (0, 0)
        }
    }
}

pub struct Granted {
    pub hold: Option<Hold>,
    pub output: NonZeroU32,
}

pub fn enforcing(state: &PluginState) -> bool {
    state.policy().flag(&ENFORCE_BUDGETS)
}

pub async fn reserve(
    state: &PluginState,
    user: UserId,
    at: OffsetDateTime,
    input: u32,
    output: NonZeroU32,
) -> Result<Granted, GatewayError> {
    let unchanged = Granted { hold: None, output };
    if !enforcing(state) {
        return Ok(unchanged);
    }
    let pool = state.db.pool();
    let rules: Vec<Rule> = effective_rules(&store::rules_for(pool, user).await?)
        .into_iter()
        .filter(|rule| rule.limit.is_some())
        .collect();
    if rules.is_empty() {
        return Ok(unchanged);
    }
    let windows = Windows::at(at);
    let mut transaction = pool.begin().await?;
    let mut allowed = output.get();
    for rule in &rules {
        let spend = store::lock_spend(
            &mut transaction,
            user,
            rule.period,
            windows.starts_on(rule.period),
            at,
        )
        .await?;
        match judge(rule, &spend, input, allowed) {
            Verdict::Allow { output } => allowed = allowed.min(output),
            Verdict::Stop => {
                transaction.rollback().await?;
                return Err(over_budget(rule, &spend, at));
            }
        }
    }
    let granted = NonZeroU32::new(allowed).unwrap_or(NonZeroU32::MIN);
    let hold = Hold {
        input: i64::from(input),
        output: i64::from(granted.get()),
        rules,
    };
    for rule in &hold.rules {
        store::reserve(
            &mut *transaction,
            user,
            rule.period,
            windows.starts_on(rule.period),
            hold.input,
            hold.output,
        )
        .await?;
    }
    transaction.commit().await?;
    Ok(Granted {
        hold: Some(hold),
        output: granted,
    })
}

fn over_budget(rule: &Rule, spend: &Spend, at: OffsetDateTime) -> GatewayError {
    let resets = resets_at(rule.period, at);
    let wait = resets - at;
    let limit = rule.limit.unwrap_or(0).saturating_add(spend.top_up);
    let message = format!(
        "You have used your {} AI budget: {} of {} {} tokens. It resets {}, in {}. If you need more for your coursework, ask your faculty or the platform administrator.",
        rule.period.adjective(),
        grouped(spend.used(rule.measure).min(limit)),
        grouped(limit),
        rule.measure.noun(),
        reset_words(rule.period, resets),
        duration_words(wait),
    );
    GatewayError::OverBudget {
        message,
        retry_after: Duration::try_from(wait).unwrap_or(Duration::ZERO),
    }
}

pub fn reset_words(period: Period, resets: OffsetDateTime) -> String {
    match period {
        Period::Day => "at midnight IST tonight".to_owned(),
        Period::Month => format!("at midnight IST on 1 {}", resets.to_offset(IST).month()),
    }
}

pub fn duration_words(wait: time::Duration) -> String {
    let minutes = wait.whole_minutes().max(1);
    let (days, hours, minutes) = (minutes / 1440, minutes % 1440 / 60, minutes % 60);
    let unit = |count: i64, name: &str| {
        if count == 1 {
            format!("1 {name}")
        } else {
            format!("{count} {name}s")
        }
    };
    if days > 0 {
        format!("{} {}", unit(days, "day"), unit(hours, "hour"))
    } else if hours > 0 {
        format!("{} {}", unit(hours, "hour"), unit(minutes, "minute"))
    } else {
        unit(minutes, "minute")
    }
}

pub fn grouped(value: i64) -> String {
    let digits = value.unsigned_abs().to_string();
    let mut out = String::with_capacity(digits.len().saturating_add(digits.len() / 3));
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    if value < 0 { format!("-{out}") } else { out }
}

pub async fn warn_crossed(
    state: &PluginState,
    user: UserId,
    hold: &Hold,
    totals: &BTreeMap<Period, Spend>,
    windows: Windows,
    at: OffsetDateTime,
) -> Result<(), GatewayError> {
    for rule in &hold.rules {
        let (Some(limit), Some(spend)) = (rule.limit, totals.get(&rule.period)) else {
            continue;
        };
        let limit = limit.saturating_add(spend.top_up);
        let consumed = spend.used(rule.measure);
        if spend.lifted
            || consumed.saturating_mul(100) < limit.saturating_mul(i64::from(rule.warn_percent))
        {
            continue;
        }
        let starts_on = windows.starts_on(rule.period);
        if !store::mark_warned(state.db.pool(), user, rule.period, starts_on, at).await? {
            continue;
        }
        let percent = consumed.saturating_mul(100) / limit.max(1);
        state.publish(&NotificationRequested {
            recipient: user,
            topic: "gateway.budget_warning",
            reference: format!("{}-{starts_on}", rule.period.noun()),
            facts: BTreeMap::from([
                ("percent", format!("{percent}%")),
                ("period", rule.period.noun().to_owned()),
                ("used", grouped(consumed)),
                ("limit", grouped(limit)),
                ("measure", rule.measure.noun().to_owned()),
                (
                    "resets",
                    reset_words(rule.period, resets_at(rule.period, at)),
                ),
            ]),
        });
    }
    Ok(())
}
