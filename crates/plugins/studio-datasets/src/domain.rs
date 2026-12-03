use std::collections::BTreeSet;
use std::fmt;

use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub(crate) const MAX_NAME_CHARS: usize = 80;
pub(crate) const MAX_DESCRIPTION_CHARS: usize = 2_000;
pub(crate) const MAX_SOURCE_CHARS: usize = 300;
pub(crate) const MAX_LICENCE_CHARS: usize = 120;
pub(crate) const MAX_REASON_CHARS: usize = 300;
const SLUG_STEM_CHARS: usize = 50;
const FALLBACK_SLUG: &str = "dataset";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Kind {
    Reva,
    Private,
    Shared,
}

impl Kind {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Reva => "reva",
            Self::Private => "private",
            Self::Shared => "shared",
        }
    }

    pub(crate) fn parse(text: &str) -> Self {
        match text {
            "reva" => Self::Reva,
            "shared" => Self::Shared,
            _ => Self::Private,
        }
    }
}

impl fmt::Display for Kind {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.as_str())
    }
}

pub(crate) struct Viewer {
    pub(crate) id: Uuid,
    pub(crate) batches: BTreeSet<Uuid>,
    pub(crate) moderates: bool,
}

pub(crate) struct Visibility<'a> {
    pub(crate) owner: Uuid,
    pub(crate) kind: Kind,
    pub(crate) hidden: bool,
    pub(crate) audience: &'a [Uuid],
}

impl Visibility<'_> {
    pub(crate) fn seen_by(&self, viewer: &Viewer) -> bool {
        if self.owner == viewer.id {
            return true;
        }
        match self.kind {
            Kind::Private => false,
            _ if self.hidden => viewer.moderates,
            Kind::Shared => true,
            Kind::Reva => {
                viewer.moderates
                    || self.audience.is_empty()
                    || self
                        .audience
                        .iter()
                        .any(|batch| viewer.batches.contains(batch))
            }
        }
    }
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum SharingRefusal {
    #[error(
        "This dataset is marked as holding personal data, so it stays private. Remove the personal data and untick the box before sharing it."
    )]
    PersonalData,
    #[error(
        "Choose a licence before sharing, such as CC BY 4.0, so others know how they may use the data."
    )]
    NoLicence,
}

pub(crate) fn check_sharing(
    kind: Kind,
    personal_data: bool,
    licence: Option<&str>,
) -> Result<(), SharingRefusal> {
    if kind == Kind::Private {
        return Ok(());
    }
    if personal_data {
        return Err(SharingRefusal::PersonalData);
    }
    if licence.is_none_or(|licence| licence.trim().is_empty()) {
        return Err(SharingRefusal::NoLicence);
    }
    Ok(())
}

pub(crate) fn slug_stem(name: &str) -> String {
    let mut stem = String::new();
    for character in name.chars().flat_map(char::to_lowercase) {
        if character.is_ascii_lowercase() || character.is_ascii_digit() {
            stem.push(character);
        } else if !stem.is_empty() && !stem.ends_with('-') {
            stem.push('-');
        }
        if stem.len() >= SLUG_STEM_CHARS {
            break;
        }
    }
    let stem = stem.trim_end_matches('-');
    if stem.is_empty() {
        FALLBACK_SLUG.to_owned()
    } else {
        stem.to_owned()
    }
}

pub(crate) fn slug_candidate(stem: &str, attempt: u32) -> String {
    if attempt <= 1 {
        stem.to_owned()
    } else {
        format!("{stem}-{attempt}")
    }
}

pub(crate) fn clean_text(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(crate) fn bounded(
    text: &str,
    what: &str,
    limit: usize,
    required: bool,
) -> Result<String, String> {
    let text = text.trim();
    if required && text.is_empty() {
        return Err(format!("Give the dataset a {what}."));
    }
    if text.chars().count() > limit {
        return Err(format!(
            "The {what} is longer than {limit} characters. Shorten it."
        ));
    }
    Ok(text.to_owned())
}

pub(crate) fn size_text(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1_024 {
        return format!("{bytes} bytes");
    }
    let mut value = bytes;
    let mut unit = 0;
    while value >= 1_024 * 1_024 && unit + 1 < UNITS.len() {
        value /= 1_024;
        unit += 1;
    }
    let whole = value / 1_024;
    let tenth = (value % 1_024) * 10 / 1_024;
    let name = UNITS.get(unit).copied().unwrap_or("TB");
    if tenth == 0 {
        format!("{whole} {name}")
    } else {
        format!("{whole}.{tenth} {name}")
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use uuid::Uuid;

    use super::{Kind, SharingRefusal, Viewer, Visibility, check_sharing, size_text, slug_stem};

    fn viewer(batches: &[Uuid], moderates: bool) -> Viewer {
        Viewer {
            id: Uuid::now_v7(),
            batches: batches.iter().copied().collect::<BTreeSet<_>>(),
            moderates,
        }
    }

    #[test]
    fn a_private_dataset_is_seen_only_by_its_owner() {
        let owner = viewer(&[], false);
        let dataset = Visibility {
            owner: owner.id,
            kind: Kind::Private,
            hidden: false,
            audience: &[],
        };

        assert!(dataset.seen_by(&owner));
        assert!(!dataset.seen_by(&viewer(&[], false)));
        assert!(!dataset.seen_by(&viewer(&[], true)));
    }

    #[test]
    fn a_reva_dataset_for_chosen_batches_is_seen_only_in_them() {
        let batch = Uuid::now_v7();
        let audience = [batch];
        let dataset = Visibility {
            owner: Uuid::now_v7(),
            kind: Kind::Reva,
            hidden: false,
            audience: &audience,
        };

        assert!(dataset.seen_by(&viewer(&[batch], false)));
        assert!(!dataset.seen_by(&viewer(&[Uuid::now_v7()], false)));
        assert!(dataset.seen_by(&viewer(&[], true)));
    }

    #[test]
    fn a_hidden_shared_dataset_is_seen_by_its_owner_and_moderators_only() {
        let owner = viewer(&[], false);
        let dataset = Visibility {
            owner: owner.id,
            kind: Kind::Shared,
            hidden: true,
            audience: &[],
        };

        assert!(dataset.seen_by(&owner));
        assert!(dataset.seen_by(&viewer(&[], true)));
        assert!(!dataset.seen_by(&viewer(&[], false)));
    }

    #[test]
    fn personal_data_and_a_missing_licence_block_sharing() {
        assert_eq!(
            check_sharing(Kind::Shared, true, Some("CC BY 4.0")),
            Err(SharingRefusal::PersonalData)
        );
        assert_eq!(
            check_sharing(Kind::Reva, false, Some("  ")),
            Err(SharingRefusal::NoLicence)
        );
        assert_eq!(check_sharing(Kind::Private, true, None), Ok(()));
        assert_eq!(check_sharing(Kind::Shared, false, Some("MIT")), Ok(()));
    }

    #[test]
    fn slugs_are_lowercase_words_joined_by_dashes() {
        assert_eq!(slug_stem("Quiz Answers (2026)"), "quiz-answers-2026");
        assert_eq!(slug_stem("  ..  "), "dataset");
        assert_eq!(slug_stem("Ünïcode only"), "n-code-only");
    }

    #[test]
    fn sizes_read_as_people_say_them() {
        assert_eq!(size_text(512), "512 bytes");
        assert_eq!(size_text(2 * 1_024 * 1_024 * 1_024), "2 GB");
        assert_eq!(size_text(1_536 * 1_024), "1.5 MB");
    }
}
