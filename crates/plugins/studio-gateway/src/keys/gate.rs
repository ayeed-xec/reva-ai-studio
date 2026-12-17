use std::collections::{HashMap, VecDeque};
use std::num::NonZeroU32;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use studio_plugin::{Caller, Permission, PluginState};
use studio_ports::roster::PersonId;
use time::OffsetDateTime;
use tokio::time::Instant;
use uuid::Uuid;

use super::{KeyRules, store};
use crate::budget::{self, Period, ist_day};
use crate::domain::Priority;
use crate::error::GatewayError;
use crate::gateway::Gateway;
use crate::service::{KEY_PREFIX, digest};

const WINDOW: Duration = Duration::from_secs(60);
const PRUNE_ABOVE: usize = 4096;
const STUDENT_ROLE: &str = "student";
const PLAN_LABS: Permission = Permission::new("planner.manage");

#[derive(Default)]
pub struct KeyPace {
    sent: Mutex<HashMap<Uuid, VecDeque<Instant>>>,
}

impl KeyPace {
    pub fn take(&self, key: Uuid, limit: u32, now: Instant) -> Result<(), Duration> {
        let mut sent = self.sent.lock().unwrap_or_else(PoisonError::into_inner);
        if sent.len() > PRUNE_ABOVE {
            sent.retain(|_, times| {
                times
                    .back()
                    .is_some_and(|last| now.saturating_duration_since(*last) < WINDOW)
            });
        }
        let times = sent.entry(key).or_default();
        while times
            .front()
            .is_some_and(|first| now.saturating_duration_since(*first) >= WINDOW)
        {
            times.pop_front();
        }
        let allowed = usize::try_from(limit).unwrap_or(usize::MAX);
        if times.len() >= allowed {
            let wait = times.front().map_or(WINDOW, |first| {
                WINDOW.saturating_sub(now.saturating_duration_since(*first))
            });
            return Err(wait);
        }
        times.push_back(now);
        Ok(())
    }
}

pub struct KeyTicket {
    key: Uuid,
    rules: KeyRules,
}

impl KeyTicket {
    pub fn key(&self) -> Uuid {
        self.key
    }
}

pub struct KeyStanding {
    rules: KeyRules,
    role_name: Option<String>,
    daily_tokens: Option<i64>,
    used_today: i64,
}

impl KeyStanding {
    pub fn priority(&self) -> Priority {
        if self.rules.lab_priority {
            Priority::Playground
        } else {
            Priority::GradedWork
        }
    }
}

pub async fn admit(
    gateway: &Gateway,
    state: &PluginState,
    caller: &Caller,
    secret: Option<&str>,
    now: OffsetDateTime,
) -> Result<Option<KeyTicket>, GatewayError> {
    let Some(secret) = secret.filter(|secret| secret.starts_with(KEY_PREFIX)) else {
        return Ok(None);
    };
    let pool = state.db.pool();
    let Some(key) = crate::store::access_key_id(pool, &digest(secret), caller.user(), now).await?
    else {
        return Ok(None);
    };
    let rules = store::rules(pool).await?;
    gateway
        .key_pace
        .take(key, rules.requests_per_minute, Instant::now())
        .map_err(|retry_after| GatewayError::KeyRateLimited {
            limit: rules.requests_per_minute,
            retry_after,
        })?;
    Ok(Some(KeyTicket { key, rules }))
}

pub async fn standing(
    gateway: &Gateway,
    state: &PluginState,
    caller: &Caller,
    ticket: &KeyTicket,
    now: OffsetDateTime,
) -> Result<KeyStanding, GatewayError> {
    let user = caller.user();
    let found = store::gate(state.db.pool(), user, ist_day(now)).await?;
    if ticket.rules.pause_in_restricted_labs && !caller.holds(PLAN_LABS) {
        let person = PersonId::from_uuid(user.as_uuid());
        match gateway.lab_hours().restricted_lab(person, now).await {
            Ok(Some(lab)) => {
                return Err(GatewayError::KeyPausedInLab {
                    lab: lab.title,
                    until: lab.ends_at,
                });
            }
            Ok(None) => {}
            Err(error) if may_be_a_student(found.role_key.as_deref()) => {
                return Err(error.into());
            }
            Err(error) => {
                tracing::warn!(%error, "the running labs could not be checked for a key that is not a student's");
            }
        }
    }
    Ok(KeyStanding {
        rules: ticket.rules,
        role_name: found.role_name,
        daily_tokens: found.daily_tokens,
        used_today: found.used_today,
    })
}

fn may_be_a_student(role: Option<&str>) -> bool {
    role.is_none_or(|role| role == STUDENT_ROLE)
}

pub fn spend(
    standing: &KeyStanding,
    prompt_tokens: u32,
    granted: NonZeroU32,
    now: OffsetDateTime,
) -> Result<NonZeroU32, GatewayError> {
    let Some(daily) = standing.daily_tokens else {
        return Ok(granted);
    };
    let left = daily.saturating_sub(standing.used_today);
    let room = left.saturating_sub(i64::from(prompt_tokens));
    let Some(room) = u32::try_from(room).ok().and_then(NonZeroU32::new) else {
        let resets = budget::resets_at(Period::Day, now);
        let retry_after = Duration::try_from(resets - now).unwrap_or(Duration::ZERO);
        return Err(GatewayError::KeyBudgetSpent {
            message: spent_words(standing, daily, retry_after),
            retry_after,
        });
    };
    Ok(granted.min(room))
}

fn spent_words(standing: &KeyStanding, daily: i64, wait: Duration) -> String {
    let whose = standing.role_name.as_ref().map_or_else(
        || "your role may use".to_owned(),
        |role| format!("people with the {role} role may use"),
    );
    let minutes = wait.as_secs().div_ceil(60).max(1);
    let when = if minutes < 60 {
        format!("{minutes} minutes")
    } else {
        format!("{} hours", minutes.div_ceil(60))
    };
    format!(
        "Your access keys have used {} of the {} tokens a day {whose} through access keys, so this request would go over. The count starts again at midnight India time, in about {when}. Chat and the AI help in your labs are not affected.",
        budget::grouped(standing.used_today),
        budget::grouped(daily),
    )
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use tokio::time::Instant;
    use uuid::Uuid;

    use super::KeyPace;

    #[test]
    fn a_key_may_send_its_limit_in_a_minute_and_learns_when_it_may_send_again() {
        let pace = KeyPace::default();
        let key = Uuid::now_v7();
        let start = Instant::now();
        assert_eq!(pace.take(key, 2, start), Ok(()));
        assert_eq!(pace.take(key, 2, start + Duration::from_secs(10)), Ok(()));
        assert_eq!(
            pace.take(key, 2, start + Duration::from_secs(20)),
            Err(Duration::from_secs(40))
        );
        assert_eq!(pace.take(Uuid::now_v7(), 2, start), Ok(()));
        assert_eq!(pace.take(key, 2, start + Duration::from_secs(60)), Ok(()));
        assert_eq!(
            pace.take(key, 2, start + Duration::from_secs(61)),
            Err(Duration::from_secs(9))
        );
    }
}
