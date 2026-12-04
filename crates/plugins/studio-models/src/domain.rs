use serde::{Deserialize, Serialize};

pub(crate) const MAX_NAME_CHARS: usize = 80;
pub(crate) const MAX_TEXT_CHARS: usize = 2_000;
pub(crate) const MAX_SLUG_CHARS: usize = 60;
pub(crate) const PRIVATE_PREFIX: &str = "private/";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "models_source", rename_all = "snake_case")]
pub(crate) enum Source {
    HuggingFace,
    Upload,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "models_state", rename_all = "snake_case")]
pub(crate) enum ModelState {
    Downloading,
    Uploading,
    Checking,
    Ready,
    Failed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "models_engine_state", rename_all = "snake_case")]
pub(crate) enum EngineState {
    Starting,
    Running,
    Stopped,
    Failed,
}

impl EngineState {
    pub(crate) fn live(self) -> bool {
        matches!(self, Self::Starting | Self::Running)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "models_audience", rename_all = "snake_case")]
pub(crate) enum Audience {
    Researchers,
    Everyone,
}

impl Audience {
    pub(crate) fn tier(self) -> &'static str {
        match self {
            Self::Researchers => "researcher",
            Self::Everyone => "student",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "models_request_state", rename_all = "snake_case")]
pub enum RequestState {
    Waiting,
    Copying,
    Approved,
    Published,
    Declined,
    Withdrawn,
    Unpublished,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Approve,
    Decline,
    Withdraw,
    CopyDone,
    CopyFailed,
    Served,
    Unpublish,
}

impl RequestState {
    pub fn open(self) -> bool {
        matches!(
            self,
            Self::Waiting | Self::Copying | Self::Approved | Self::Published
        )
    }

    pub fn shared(self) -> bool {
        matches!(self, Self::Approved | Self::Published)
    }

    pub fn after(self, step: Step) -> Option<Self> {
        match (self, step) {
            (Self::Waiting, Step::Approve) => Some(Self::Copying),
            (Self::Waiting | Self::Approved, Step::Decline) => Some(Self::Declined),
            (Self::Waiting, Step::Withdraw) => Some(Self::Withdrawn),
            (Self::Copying, Step::CopyDone) => Some(Self::Approved),
            (Self::Copying, Step::CopyFailed) => Some(Self::Waiting),
            (Self::Approved, Step::Served) => Some(Self::Published),
            (Self::Approved | Self::Published, Step::Unpublish) => Some(Self::Unpublished),
            _ => None,
        }
    }
}

pub(crate) fn slug(name: &str) -> Option<String> {
    let mut slug = String::new();
    for character in name.trim().chars() {
        if character.is_ascii_alphanumeric() || character == '.' {
            slug.push(character.to_ascii_lowercase());
        } else if !slug.is_empty() && !slug.ends_with('-') {
            slug.push('-');
        }
    }
    let slug: String = slug
        .trim_matches(|character| character == '-' || character == '.')
        .chars()
        .take(MAX_SLUG_CHARS)
        .collect();
    let slug = slug.trim_end_matches(['-', '.']).to_owned();
    let starts_plain = slug
        .chars()
        .next()
        .is_some_and(|first| first.is_ascii_alphanumeric());
    (starts_plain && !slug.contains("..")).then_some(slug)
}

pub(crate) fn private_name(slug: &str) -> String {
    format!("{PRIVATE_PREFIX}{slug}")
}

pub(crate) fn plain_text(
    what: &str,
    text: &str,
    longest: usize,
    required: bool,
) -> Result<String, String> {
    let text = text.trim();
    if required && text.is_empty() {
        return Err(format!("Give the {what}."));
    }
    if text.chars().count() > longest {
        return Err(format!(
            "The {what} can be at most {longest} characters long."
        ));
    }
    Ok(text.to_owned())
}

pub(crate) struct Space {
    pub(crate) quota: u64,
    pub(crate) used: u64,
}

impl Space {
    pub(crate) fn fits(&self, more: u64) -> bool {
        self.used.saturating_add(more) <= self.quota
    }

    pub(crate) fn left(&self) -> u64 {
        self.quota.saturating_sub(self.used)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_request_is_shared_only_after_an_admin_approves_it() {
        let waiting = RequestState::Waiting;

        assert!(!waiting.shared());
        assert_eq!(waiting.after(Step::Served), None);
        assert_eq!(waiting.after(Step::CopyDone), None);
        assert_eq!(waiting.after(Step::Unpublish), None);
        let copying = waiting.after(Step::Approve);
        assert_eq!(copying, Some(RequestState::Copying));
        assert!(!RequestState::Copying.shared());
        assert_eq!(
            RequestState::Copying.after(Step::CopyDone),
            Some(RequestState::Approved)
        );
        assert_eq!(
            RequestState::Approved.after(Step::Served),
            Some(RequestState::Published)
        );
        assert!(RequestState::Published.shared());
    }

    #[test]
    fn closed_requests_stay_closed() {
        for closed in [
            RequestState::Declined,
            RequestState::Withdrawn,
            RequestState::Unpublished,
        ] {
            assert!(!closed.open());
            for step in [
                Step::Approve,
                Step::Decline,
                Step::Withdraw,
                Step::CopyDone,
                Step::CopyFailed,
                Step::Served,
                Step::Unpublish,
            ] {
                assert_eq!(closed.after(step), None, "{closed:?} {step:?}");
            }
        }
    }

    #[test]
    fn a_failed_copy_returns_the_request_to_the_admin_and_only_admins_unpublish() {
        assert_eq!(
            RequestState::Copying.after(Step::CopyFailed),
            Some(RequestState::Waiting)
        );
        assert_eq!(
            RequestState::Published.after(Step::Unpublish),
            Some(RequestState::Unpublished)
        );
        assert_eq!(RequestState::Published.after(Step::Withdraw), None);
        assert_eq!(RequestState::Copying.after(Step::Decline), None);
    }

    #[test]
    fn names_become_plain_folder_names() {
        assert_eq!(slug("Llama 3 Tuned!").as_deref(), Some("llama-3-tuned"));
        assert_eq!(slug("Qwen2.5 0.5B").as_deref(), Some("qwen2.5-0.5b"));
        assert_eq!(slug("  ---  "), None);
        assert_eq!(slug("../etc"), Some("etc".to_owned()));
        assert_eq!(private_name("x"), "private/x");
    }

    #[test]
    fn the_quota_counts_what_is_kept_and_what_is_coming() {
        let space = Space {
            quota: 100,
            used: 60,
        };

        assert!(space.fits(40));
        assert!(!space.fits(41));
        assert_eq!(space.left(), 40);
    }
}
