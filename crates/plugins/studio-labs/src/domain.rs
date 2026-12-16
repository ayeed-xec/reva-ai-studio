use std::fmt;
use std::num::NonZeroU32;

use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

pub const NOTEBOOK: &str = "notebook.ipynb";
pub const CHECKS: &str = "checks.py";
pub const SOLUTION: &str = "solution.ipynb";
pub const FACULTY_ONLY: [&str; 2] = [CHECKS, SOLUTION];
pub const DEFAULT_SERVER_MEMORY_MB: u32 = 1024;

const MEMORY_MB: (u32, u32) = (256, 16_384);
const TOKENS: (u32, u32) = (1, 8192);

macro_rules! entity_id {
    ($name:ident) => {
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, sqlx::Type)]
        #[serde(transparent)]
        #[sqlx(transparent)]
        pub struct $name(Uuid);

        impl $name {
            pub fn as_uuid(self) -> Uuid {
                self.0
            }

            #[allow(dead_code)]
            pub fn from_uuid(id: Uuid) -> Self {
                Self(id)
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.simple().fmt(formatter)
            }
        }
    };
    ($name:ident, generated) => {
        entity_id!($name);

        impl $name {
            pub fn generate() -> Self {
                Self(Uuid::now_v7())
            }
        }
    };
}

entity_id!(LabId, generated);
entity_id!(ClassSlotId, generated);
entity_id!(AssignmentId, generated);
entity_id!(CohortId);

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[error("{field}: {advice}")]
pub struct Invalid {
    pub field: &'static str,
    pub advice: String,
}

impl Invalid {
    pub fn new(field: &'static str, advice: impl Into<String>) -> Self {
        Self {
            field,
            advice: advice.into(),
        }
    }
}

fn bounded_text(field: &'static str, value: &str, max: usize) -> Result<String, Invalid> {
    let value = value.trim();
    if value.is_empty() || value.chars().count() > max {
        return Err(Invalid::new(field, format!("write 1 to {max} characters")));
    }
    Ok(value.to_owned())
}

macro_rules! text_value {
    ($name:ident) => {
        impl $name {
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str(&self.0)
            }
        }
    };
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LabSlug(String);

impl LabSlug {
    pub fn parse(value: &str) -> Result<Self, Invalid> {
        let value = value.trim();
        let mut chars = value.chars();
        let well_formed = chars
            .next()
            .is_some_and(|first| first.is_ascii_alphanumeric())
            && chars.all(|c| c.is_ascii_alphanumeric() || c == '-')
            && value.len() <= 40;
        if !well_formed {
            return Err(Invalid::new(
                "slug",
                "use 1 to 40 letters, digits and hyphens, starting with a letter or digit, such as G21",
            ));
        }
        Ok(Self(value.to_owned()))
    }
}

text_value!(LabSlug);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LabTitle(String);

impl LabTitle {
    pub fn parse(value: &str) -> Result<Self, Invalid> {
        bounded_text("title", value, 120).map(Self)
    }
}

text_value!(LabTitle);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Summary(String);

impl Summary {
    pub fn parse(value: &str) -> Result<Self, Invalid> {
        let value = value.trim();
        if value.chars().count() > 2000 {
            return Err(Invalid::new(
                "summary",
                "keep the summary to 2,000 characters",
            ));
        }
        Ok(Self(value.to_owned()))
    }
}

text_value!(Summary);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClassName(String);

impl ClassName {
    pub fn parse(value: &str) -> Result<Self, Invalid> {
        bounded_text("name", value, 80).map(Self)
    }
}

text_value!(ClassName);

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct FileName(String);

impl FileName {
    pub fn parse(value: &str) -> Result<Self, Invalid> {
        let well_formed = !value.starts_with('.')
            && (1..=100).contains(&value.len())
            && value
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'));
        if !well_formed {
            return Err(Invalid::new(
                "file name",
                "use 1 to 100 letters, digits, '.', '-' and '_', not starting with '.', such as notebook.ipynb",
            ));
        }
        Ok(Self(value.to_owned()))
    }
}

text_value!(FileName);

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "labs_rung", rename_all = "snake_case")]
pub enum Rung {
    CpuOnly,
    ClassModel,
    FrozenModel,
    TrainingSlice,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "snake_case")]
#[sqlx(type_name = "labs_runtime", rename_all = "snake_case")]
pub enum RuntimeKind {
    Browser,
    Server,
    Either,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounded(NonZeroU32);

impl Bounded {
    fn within(field: &'static str, value: u32, (min, max): (u32, u32)) -> Result<Self, Invalid> {
        NonZeroU32::new(value)
            .filter(|value| (min..=max).contains(&value.get()))
            .map(Self)
            .ok_or_else(|| Invalid::new(field, format!("choose a value from {min} to {max}")))
    }

    pub fn get(self) -> u32 {
        self.0.get()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Runtime {
    Browser,
    Server { memory_mb: Bounded },
    Either { memory_mb: Bounded },
}

impl Runtime {
    pub fn kind(self) -> RuntimeKind {
        match self {
            Self::Browser => RuntimeKind::Browser,
            Self::Server { .. } => RuntimeKind::Server,
            Self::Either { .. } => RuntimeKind::Either,
        }
    }

    pub fn memory_mb(self) -> Option<u32> {
        match self {
            Self::Browser => None,
            Self::Server { memory_mb } | Self::Either { memory_mb } => Some(memory_mb.get()),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Manifest {
    pub rung: Rung,
    pub runtime: Runtime,
    pub input_tokens: Bounded,
    pub output_tokens: Bounded,
}

impl Manifest {
    pub fn new(
        rung: Rung,
        runtime: RuntimeKind,
        memory_mb: Option<u32>,
        input_tokens: u32,
        output_tokens: u32,
    ) -> Result<Self, Invalid> {
        let runtime = match (runtime, memory_mb) {
            (RuntimeKind::Browser, None) => Runtime::Browser,
            (RuntimeKind::Browser, Some(_)) => {
                return Err(Invalid::new(
                    "memory_mb",
                    "a browser notebook runs on the student's machine; set memory only for a server notebook",
                ));
            }
            (RuntimeKind::Server, memory_mb) => Runtime::Server {
                memory_mb: server_memory(memory_mb)?,
            },
            (RuntimeKind::Either, memory_mb) => Runtime::Either {
                memory_mb: server_memory(memory_mb)?,
            },
        };
        if rung == Rung::TrainingSlice && runtime.kind() != RuntimeKind::Server {
            return Err(Invalid::new(
                "runtime",
                "training together on the shared GPU needs a notebook on a REVA server; choose that",
            ));
        }
        Ok(Self {
            rung,
            runtime,
            input_tokens: Bounded::within("input_tokens", input_tokens, TOKENS)?,
            output_tokens: Bounded::within("output_tokens", output_tokens, TOKENS)?,
        })
    }
}

fn server_memory(memory_mb: Option<u32>) -> Result<Bounded, Invalid> {
    Bounded::within(
        "memory_mb",
        memory_mb.unwrap_or(DEFAULT_SERVER_MEMORY_MB),
        MEMORY_MB,
    )
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct VersionNumber(NonZeroU32);

impl VersionNumber {
    pub const FIRST: Self = Self(NonZeroU32::MIN);

    pub fn new(value: u32) -> Option<Self> {
        NonZeroU32::new(value).map(Self)
    }

    pub fn get(self) -> u32 {
        self.0.get()
    }

    pub fn next(self) -> Option<Self> {
        self.0.checked_add(1).map(Self)
    }
}

impl fmt::Display for VersionNumber {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(formatter)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lab {
    pub id: LabId,
    pub slug: LabSlug,
    pub title: LabTitle,
    pub summary: Summary,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    pub number: VersionNumber,
    pub manifest: Manifest,
    pub published_at: Option<OffsetDateTime>,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum Rejected {
    #[error(
        "Version {number} of {slug} is published and cannot change. Start a new version to make changes."
    )]
    Published {
        slug: LabSlug,
        number: VersionNumber,
    },
    #[error(
        "Version {number} of {slug} is still a draft. Edit it, or publish it before starting another version."
    )]
    DraftExists {
        slug: LabSlug,
        number: VersionNumber,
    },
    #[error("The lab bundle has no {}. Upload the missing files before publishing.", .missing.join(" and no "))]
    BundleIncomplete { missing: Vec<&'static str> },
}

impl Version {
    pub fn ensure_draft(&self, slug: &LabSlug) -> Result<(), Rejected> {
        match self.published_at {
            Some(_) => Err(Rejected::Published {
                slug: slug.clone(),
                number: self.number,
            }),
            None => Ok(()),
        }
    }

    pub fn ensure_published(&self, slug: &LabSlug) -> Result<(), Rejected> {
        match self.published_at {
            Some(_) => Ok(()),
            None => Err(Rejected::DraftExists {
                slug: slug.clone(),
                number: self.number,
            }),
        }
    }
}

pub fn for_students(name: &FileName) -> bool {
    !FACULTY_ONLY.contains(&name.as_str())
}

pub fn ensure_bundle_complete(files: &[FileName]) -> Result<(), Rejected> {
    let missing: Vec<&'static str> = [NOTEBOOK, CHECKS]
        .into_iter()
        .filter(|required| !files.iter().any(|file| file.as_str() == *required))
        .collect();
    if missing.is_empty() {
        Ok(())
    } else {
        Err(Rejected::BundleIncomplete { missing })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_server_notebook_gets_one_gigabyte_unless_the_manifest_says_otherwise() {
        let manifest = Manifest::new(Rung::FrozenModel, RuntimeKind::Server, None, 512, 128);

        assert_eq!(
            manifest.map(|manifest| manifest.runtime.memory_mb()),
            Ok(Some(DEFAULT_SERVER_MEMORY_MB))
        );
    }

    #[test]
    fn a_browser_notebook_takes_no_memory_limit() {
        let refused = Manifest::new(Rung::CpuOnly, RuntimeKind::Browser, Some(512), 512, 128);

        assert_eq!(refused.map_err(|invalid| invalid.field), Err("memory_mb"));
    }

    #[test]
    fn students_may_choose_a_gpu_only_on_labs_that_do_not_train() {
        let either = Manifest::new(Rung::FrozenModel, RuntimeKind::Either, None, 512, 128);
        let training = Manifest::new(Rung::TrainingSlice, RuntimeKind::Either, None, 512, 128);

        assert_eq!(
            either.map(|manifest| manifest.runtime.memory_mb()),
            Ok(Some(DEFAULT_SERVER_MEMORY_MB))
        );
        assert_eq!(training.map_err(|invalid| invalid.field), Err("runtime"));
    }

    #[test]
    fn token_caps_stay_within_what_the_gateway_serves() {
        for (input, output) in [(0, 128), (512, 0), (8193, 128)] {
            assert!(
                Manifest::new(Rung::ClassModel, RuntimeKind::Browser, None, input, output).is_err()
            );
        }
        assert!(Manifest::new(Rung::ClassModel, RuntimeKind::Browser, None, 2048, 128).is_ok());
    }

    #[test]
    fn slugs_are_short_codes_without_spaces() {
        assert!(LabSlug::parse("G21").is_ok());
        assert!(LabSlug::parse("rag-basics-2").is_ok());
        assert!(LabSlug::parse("-G21").is_err());
        assert!(LabSlug::parse("G 21").is_err());
    }

    #[test]
    fn bundle_file_names_cannot_leave_the_version_folder() {
        assert!(FileName::parse("train.csv").is_ok());
        assert!(FileName::parse("../secrets").is_err());
        assert!(FileName::parse("data/train.csv").is_err());
        assert!(FileName::parse(".env").is_err());
    }

    #[test]
    fn checks_and_solutions_stay_with_faculty() -> Result<(), Invalid> {
        assert!(for_students(&FileName::parse(NOTEBOOK)?));
        assert!(for_students(&FileName::parse("train.csv")?));
        assert!(!for_students(&FileName::parse(CHECKS)?));
        assert!(!for_students(&FileName::parse(SOLUTION)?));
        Ok(())
    }

    #[test]
    fn the_bundle_needs_a_notebook_and_checks() -> Result<(), Invalid> {
        let notebook_only = [FileName::parse(NOTEBOOK)?];

        assert_eq!(
            ensure_bundle_complete(&notebook_only),
            Err(Rejected::BundleIncomplete {
                missing: vec![CHECKS]
            })
        );
        Ok(())
    }
}
