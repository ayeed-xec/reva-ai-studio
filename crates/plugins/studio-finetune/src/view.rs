use serde::Serialize;
use time::OffsetDateTime;

use crate::aidaptiv::service::AidaptivOption;
use crate::booking::{Booking, BookingId};
use crate::class::admission::QueuePlace;
use crate::class::estimate::{Recipe, vram_mib};
use crate::class::view::ClassOptions;
use crate::domain::RunScope;
use crate::run::RunId;
use crate::store::{Artefact, ContinuableRun, MetricSample, RunRecord, RunSummary};
use crate::template::{BaseModel, Template};

#[derive(Serialize)]
pub(crate) struct RunOptions {
    pub(crate) scope: RunScope,
    pub(crate) templates: Vec<TemplateOption>,
    pub(crate) models: Vec<ModelOption>,
    pub(crate) bookings: Vec<BookingOption>,
    pub(crate) continuable: Vec<ContinuableRun>,
    pub(crate) class: Option<ClassOptions>,
    pub(crate) can_open_lab_windows: bool,
    pub(crate) aidaptiv: Option<AidaptivOption>,
}

#[derive(Serialize)]
pub(crate) struct TemplateOption {
    id: Template,
    label: &'static str,
    summary: &'static str,
}

#[derive(Serialize)]
pub(crate) struct ModelOption {
    id: String,
    label: String,
    parameters_millions: u32,
    lora_gib: u32,
    full_gib: u32,
}

#[derive(Serialize)]
pub(crate) struct BookingOption {
    id: BookingId,
    slice: String,
    memory_gib: u32,
    #[serde(with = "time::serde::rfc3339")]
    starts_at: OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    ends_at: OffsetDateTime,
}

#[derive(Serialize)]
pub(crate) struct RunStarted {
    pub(crate) id: RunId,
}

#[derive(Serialize)]
pub(crate) struct RunList {
    pub(crate) runs: Vec<RunSummary>,
    pub(crate) cluster_reachable: bool,
}

#[derive(Serialize)]
pub(crate) struct RunDetail {
    #[serde(flatten)]
    pub(crate) run: RunRecord,
    pub(crate) metrics: Vec<MetricSample>,
    pub(crate) artefacts: Vec<Artefact>,
    pub(crate) cluster_reachable: bool,
    pub(crate) queue: Option<QueuePlace>,
}

impl RunOptions {
    pub(crate) fn research(
        models: &[BaseModel],
        bookings: &[Booking],
        continuable: Vec<ContinuableRun>,
        can_open_lab_windows: bool,
        aidaptiv: Option<AidaptivOption>,
    ) -> Self {
        Self {
            scope: RunScope::Research,
            templates: Template::ALL
                .into_iter()
                .chain(aidaptiv.as_ref().map(|_| Template::Full))
                .map(|template| TemplateOption {
                    id: template,
                    label: template.label(),
                    summary: template.summary(),
                })
                .collect(),
            models: models
                .iter()
                .map(|model| ModelOption {
                    id: model.name.to_string(),
                    label: model.label.clone(),
                    parameters_millions: model.parameters_millions.get(),
                    lora_gib: needs_gib(model, Template::Lora),
                    full_gib: needs_gib(model, Template::Full),
                })
                .collect(),
            bookings: bookings
                .iter()
                .map(|booking| BookingOption {
                    id: booking.id,
                    slice: booking.slice.label.clone(),
                    memory_gib: booking.slice.memory_gib.get(),
                    starts_at: booking.starts_at,
                    ends_at: booking.ends_at,
                })
                .collect(),
            continuable,
            class: None,
            can_open_lab_windows,
            aidaptiv,
        }
    }

    pub(crate) fn class(class: Option<ClassOptions>, can_open_lab_windows: bool) -> Self {
        Self {
            scope: RunScope::Student,
            templates: Vec::new(),
            models: Vec::new(),
            bookings: Vec::new(),
            continuable: Vec::new(),
            class,
            can_open_lab_windows,
            aidaptiv: None,
        }
    }
}

fn needs_gib(model: &BaseModel, template: Template) -> u32 {
    vram_mib(&Recipe {
        parameters_millions: model.parameters_millions.get(),
        template,
        lora_rank: 16,
        micro_batch: 1,
        seq_len: 2_048,
    })
    .div_ceil(1_024)
}
