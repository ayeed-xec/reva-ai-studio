use std::collections::BTreeSet;
use std::num::{NonZeroU8, NonZeroU16, NonZeroU32};
use std::time::Duration;

use serde::Deserialize;
use studio_compute::names::{ImageRef, Namespace, ResourceName};
use studio_ports::gpu::NodeName;
use studio_ports::value::InvalidValue;
use time::UtcOffset;

use crate::domain::cards::Card;
use crate::domain::names::{InvalidSliceId, Pool, SliceId};
use crate::domain::slice::Slice;
use crate::domain::slot::{InvalidGrid, SlotGrid};
use crate::sessions::SessionTemplate;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BookingConfig {
    pub utc_offset: String,
    pub days_ahead: NonZeroU8,
    #[serde(default)]
    pub student: Option<GridConfig>,
    pub researcher: GridConfig,
    pub slices: Vec<SliceConfig>,
    pub sessions: SessionConfig,
    pub reconcile_namespaces: Vec<String>,
    #[serde(default)]
    pub aidaptiv: AidaptivConfig,
    #[serde(default)]
    pub cards: Vec<CardConfig>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CardConfig {
    pub id: String,
    pub node: String,
    pub gpu: u8,
    pub engine: String,
    pub serving_layout: String,
    pub lendable: bool,
    #[serde(default)]
    pub lab: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AidaptivConfig {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default = "aidaptiv_stop_grace")]
    pub stop_grace_seconds: u64,
}

impl Default for AidaptivConfig {
    fn default() -> Self {
        Self {
            enabled: false,
            stop_grace_seconds: aidaptiv_stop_grace(),
        }
    }
}

fn aidaptiv_stop_grace() -> u64 {
    30
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GridConfig {
    pub opens_hour: u8,
    pub closes_hour: u8,
    pub slot_hours: NonZeroU8,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SliceConfig {
    pub id: String,
    pub node: String,
    pub gpu: u8,
    pub mig_instance: Option<u8>,
    pub size_gb: NonZeroU16,
    pub pool: Pool,
    pub resource: String,
    pub purpose: String,
    pub bookable: bool,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SessionConfig {
    pub namespace: String,
    pub image: String,
    pub command: Vec<String>,
    pub memory_mib: NonZeroU32,
    pub stop_grace_seconds: u64,
}

#[derive(Debug, Clone)]
pub struct Settings {
    pub student: SlotGrid,
    pub researcher: SlotGrid,
    pub slices: Vec<Slice>,
    pub sessions: SessionTemplate,
    pub reconcile_namespaces: Vec<Namespace>,
    pub aidaptiv: AidaptivSettings,
    pub cards: Vec<Card>,
    pub days_ahead: NonZeroU8,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AidaptivSettings {
    pub enabled: bool,
    pub stop_grace: Duration,
}

#[derive(Debug, thiserror::Error)]
pub enum SettingsError {
    #[error("booking.utc_offset {0:?} must be written like +05:30")]
    Offset(String),
    #[error("booking.{pool}: {source}")]
    Grid {
        pool: &'static str,
        source: InvalidGrid,
    },
    #[error("booking.slices: {0}")]
    SliceId(#[from] InvalidSliceId),
    #[error("booking: {0}")]
    Value(#[from] InvalidValue),
    #[error("booking.slices: slice {0} is listed more than once")]
    DuplicateSlice(SliceId),
    #[error("booking.slices: slice {0} needs a purpose, such as \"Student bookings\"")]
    NoPurpose(SliceId),
    #[error("booking.cards: card {0} is listed more than once")]
    DuplicateCard(SliceId),
    #[error("booking.cards: card {0} needs its engine and its serving layout, such as 4g.96gb")]
    IncompleteCard(SliceId),
}

impl Settings {
    pub fn grid(&self, pool: Pool) -> &SlotGrid {
        match pool {
            Pool::Student => &self.student,
            Pool::Researcher => &self.researcher,
        }
    }

    pub fn offset(&self) -> UtcOffset {
        self.student.offset()
    }
}

impl TryFrom<BookingConfig> for Settings {
    type Error = SettingsError;

    fn try_from(config: BookingConfig) -> Result<Self, Self::Error> {
        let offset = parse_offset(&config.utc_offset)
            .ok_or_else(|| SettingsError::Offset(config.utc_offset.clone()))?;
        let grid = |pool: &'static str, grid: &GridConfig| {
            SlotGrid::new(
                offset,
                grid.opens_hour,
                grid.closes_hour,
                grid.slot_hours,
                config.days_ahead,
            )
            .map_err(|source| SettingsError::Grid { pool, source })
        };
        Ok(Self {
            student: grid(
                "student",
                config.student.as_ref().unwrap_or(&config.researcher),
            )?,
            researcher: grid("researcher", &config.researcher)?,
            slices: slices(config.slices)?,
            sessions: SessionTemplate {
                namespace: Namespace::new(config.sessions.namespace)?,
                image: ImageRef::new(config.sessions.image)?,
                command: config.sessions.command,
                memory_mib: config.sessions.memory_mib,
                stop_grace: Duration::from_secs(config.sessions.stop_grace_seconds),
            },
            reconcile_namespaces: config
                .reconcile_namespaces
                .into_iter()
                .map(Namespace::new)
                .collect::<Result<_, _>>()?,
            aidaptiv: AidaptivSettings {
                enabled: config.aidaptiv.enabled,
                stop_grace: Duration::from_secs(config.aidaptiv.stop_grace_seconds),
            },
            cards: cards(config.cards)?,
            days_ahead: config.days_ahead,
        })
    }
}

fn parse_offset(text: &str) -> Option<UtcOffset> {
    let format = time::format_description::parse_borrowed::<2>(
        "[offset_hour sign:mandatory]:[offset_minute]",
    )
    .ok()?;
    UtcOffset::parse(text, &format).ok()
}

fn slices(configured: Vec<SliceConfig>) -> Result<Vec<Slice>, SettingsError> {
    let mut seen = BTreeSet::new();
    configured
        .into_iter()
        .map(|slice| {
            let id = SliceId::new(slice.id)?;
            if !seen.insert(id.clone()) {
                return Err(SettingsError::DuplicateSlice(id));
            }
            let purpose = slice.purpose.trim().to_owned();
            if purpose.is_empty() {
                return Err(SettingsError::NoPurpose(id));
            }
            Ok(Slice {
                id,
                node: NodeName::new(slice.node)?,
                gpu_index: slice.gpu,
                mig_instance: slice.mig_instance,
                size_gb: slice.size_gb,
                pool: slice.pool,
                resource: ResourceName::new(slice.resource)?,
                purpose,
                bookable: slice.bookable,
            })
        })
        .collect()
}

fn cards(configured: Vec<CardConfig>) -> Result<Vec<Card>, SettingsError> {
    let mut seen = BTreeSet::new();
    configured
        .into_iter()
        .map(|card| {
            let id = SliceId::new(card.id)?;
            if !seen.insert(id.clone()) {
                return Err(SettingsError::DuplicateCard(id));
            }
            if card.engine.trim().is_empty() || card.serving_layout.trim().is_empty() {
                return Err(SettingsError::IncompleteCard(id));
            }
            Ok(Card {
                id,
                node: NodeName::new(card.node)?,
                gpu_index: card.gpu,
                engine: card.engine,
                serving_layout: card.serving_layout,
                lendable: card.lendable,
                lab: card.lab,
            })
        })
        .collect()
}
