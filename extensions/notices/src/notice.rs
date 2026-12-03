use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};

pub const TEXT_LIMIT: usize = 500;
pub const NOTICES_KEPT: usize = 50;
pub const SHOW_FOR: [(&str, &str); 6] = [
    ("1", "1 day"),
    ("3", "3 days"),
    ("7", "1 week"),
    ("14", "2 weeks"),
    ("28", "4 weeks"),
    ("never", "Until I remove it"),
];
pub const DEFAULT_SHOW_FOR: &str = "7";

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum NoticeError {
    #[error("Write the notice first, then post it.")]
    Empty,
    #[error("Your notice is longer than 500 characters. Shorten it and post it again.")]
    TooLong,
    #[error("Choose how long to show the notice, then post it again.")]
    UnknownLength,
    #[error("That notice was already removed.")]
    NotFound,
    #[error("Only the person who posted a notice, or an administrator, can remove it.")]
    NotYours,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Notice {
    pub id: String,
    pub text: String,
    pub posted_by: String,
    pub posted_by_name: String,
    #[serde(with = "time::serde::rfc3339")]
    pub posted_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339::option")]
    pub expires_at: Option<OffsetDateTime>,
}

pub struct Draft<'a> {
    pub text: &'a str,
    pub show_for: &'a str,
}

pub struct Poster<'a> {
    pub id: &'a str,
    pub name: &'a str,
}

impl Notice {
    pub fn is_current(&self, now: OffsetDateTime) -> bool {
        self.expires_at.is_none_or(|expires_at| expires_at > now)
    }
}

pub fn compose(
    draft: &Draft<'_>,
    poster: &Poster<'_>,
    id: String,
    now: OffsetDateTime,
) -> Result<Notice, NoticeError> {
    let text = draft.text.trim();
    if text.is_empty() {
        return Err(NoticeError::Empty);
    }
    if text.chars().count() > TEXT_LIMIT {
        return Err(NoticeError::TooLong);
    }
    let expires_at = match draft.show_for {
        "never" => None,
        days => {
            let days = SHOW_FOR
                .iter()
                .find(|(value, _)| *value == days)
                .and_then(|(value, _)| value.parse::<i64>().ok())
                .ok_or(NoticeError::UnknownLength)?;
            Some(
                now.checked_add(Duration::days(days))
                    .ok_or(NoticeError::UnknownLength)?,
            )
        }
    };
    Ok(Notice {
        id,
        text: text.to_owned(),
        posted_by: poster.id.to_owned(),
        posted_by_name: poster.name.to_owned(),
        posted_at: now,
        expires_at,
    })
}

pub fn post(notices: &mut Vec<Notice>, notice: Notice) {
    notices.insert(0, notice);
    notices.truncate(NOTICES_KEPT);
}

pub fn current(notices: &[Notice], now: OffsetDateTime) -> Vec<&Notice> {
    notices
        .iter()
        .filter(|notice| notice.is_current(now))
        .collect()
}

pub fn remove_expired(notices: &mut Vec<Notice>, now: OffsetDateTime) -> usize {
    let before = notices.len();
    notices.retain(|notice| notice.is_current(now));
    before.saturating_sub(notices.len())
}

pub fn may_remove(notice: &Notice, person: &str, is_admin: bool) -> bool {
    is_admin || notice.posted_by == person
}

pub fn remove(
    notices: &mut Vec<Notice>,
    id: &str,
    person: &str,
    is_admin: bool,
) -> Result<Notice, NoticeError> {
    let index = notices
        .iter()
        .position(|notice| notice.id == id)
        .ok_or(NoticeError::NotFound)?;
    if !notices
        .get(index)
        .is_some_and(|notice| may_remove(notice, person, is_admin))
    {
        return Err(NoticeError::NotYours);
    }
    Ok(notices.remove(index))
}

#[cfg(test)]
mod tests {
    use time::macros::datetime;

    use super::*;

    const NOW: OffsetDateTime = datetime!(2026-12-03 09:00 UTC);

    fn compose_by(person: &str, text: &str, show_for: &str) -> Result<Notice, NoticeError> {
        compose(
            &Draft { text, show_for },
            &Poster {
                id: person,
                name: "Dr Meera Iyer",
            },
            format!("{person}-{text}"),
            NOW,
        )
    }

    #[test]
    fn a_notice_shown_for_a_week_expires_seven_days_after_posting() -> Result<(), NoticeError> {
        let notice = compose_by("meera", "  Lab 3 moves to Friday. ", "7")?;
        assert_eq!(notice.text, "Lab 3 moves to Friday.");
        assert_eq!(notice.expires_at, Some(datetime!(2026-12-10 09:00 UTC)));
        assert!(notice.is_current(datetime!(2026-12-10 08:59 UTC)));
        assert!(!notice.is_current(datetime!(2026-12-10 09:00 UTC)));
        Ok(())
    }

    #[test]
    fn a_notice_without_an_end_stays_until_removed() -> Result<(), NoticeError> {
        let notice = compose_by("meera", "Office moved", "never")?;
        assert_eq!(notice.expires_at, None);
        assert!(notice.is_current(datetime!(2030-01-01 00:00 UTC)));
        Ok(())
    }

    #[test]
    fn refuses_empty_long_and_oddly_timed_notices() {
        assert_eq!(compose_by("meera", "   ", "7"), Err(NoticeError::Empty));
        assert_eq!(
            compose_by("meera", &"a".repeat(TEXT_LIMIT + 1), "7"),
            Err(NoticeError::TooLong)
        );
        assert_eq!(
            compose_by("meera", "Hi", "5"),
            Err(NoticeError::UnknownLength)
        );
    }

    #[test]
    fn removes_only_expired_notices() -> Result<(), NoticeError> {
        let mut notices = Vec::new();
        post(&mut notices, compose_by("meera", "Short", "1")?);
        post(&mut notices, compose_by("meera", "Long", "28")?);
        let later = datetime!(2026-12-05 09:00 UTC);
        assert_eq!(current(&notices, later).len(), 1);
        assert_eq!(remove_expired(&mut notices, later), 1);
        assert_eq!(notices.len(), 1);
        assert_eq!(notices[0].text, "Long");
        Ok(())
    }

    #[test]
    fn only_the_poster_or_an_administrator_removes_a_notice() -> Result<(), NoticeError> {
        let mut notices = vec![compose_by("meera", "Hi", "7")?];
        let id = notices[0].id.clone();
        assert_eq!(
            remove(&mut notices, &id, "ravi", false),
            Err(NoticeError::NotYours)
        );
        assert_eq!(
            remove(&mut notices, &id, "ravi", true).map(|notice| notice.text),
            Ok("Hi".to_owned())
        );
        assert_eq!(
            remove(&mut notices, &id, "meera", false),
            Err(NoticeError::NotFound)
        );
        Ok(())
    }

    #[test]
    fn keeps_the_newest_notices_first() -> Result<(), NoticeError> {
        let mut notices = Vec::new();
        for number in 0..=NOTICES_KEPT {
            post(&mut notices, compose_by("meera", &number.to_string(), "7")?);
        }
        assert_eq!(notices.len(), NOTICES_KEPT);
        assert_eq!(notices[0].text, NOTICES_KEPT.to_string());
        Ok(())
    }
}
