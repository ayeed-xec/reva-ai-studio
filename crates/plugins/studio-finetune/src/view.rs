use serde::Serialize;
use time::OffsetDateTime;

use crate::booking::{Booking, BookingId};
use crate::domain::{self, RunScope, STUDENT_MAX_PARAMETERS_MILLIONS, STUDENT_SLICE_MEMORY_GIB};
use crate::run::RunId;
use crate::store::{Artefact, MetricSample, RunRecord, RunSummary};
use crate::template::{BaseModel, Template};

#[derive(Serialize)]
pub(crate) struct RunOptions {
    pub(crate) scope: RunScope,
    pub(crate) student_limits: StudentLimits,
    pub(crate) templates: Vec<TemplateOption>,
    pub(crate) models: Vec<ModelOption>,
    pub(crate) bookings: Vec<BookingOption>,
}

#[derive(Serialize)]
pub(crate) struct StudentLimits {
    slice_memory_gib: u32,
    max_parameters_millions: u32,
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
    allowed: bool,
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
    allowed: bool,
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
}

impl RunOptions {
    pub(crate) fn new(scope: RunScope, models: &[BaseModel], bookings: &[Booking]) -> Self {
        let research = scope == RunScope::Research;
        Self {
            scope,
            student_limits: StudentLimits {
                slice_memory_gib: STUDENT_SLICE_MEMORY_GIB,
                max_parameters_millions: STUDENT_MAX_PARAMETERS_MILLIONS,
            },
            templates: Template::ALL
                .into_iter()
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
                    allowed: research || domain::student_may_train(model),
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
                    allowed: research || domain::student_may_use(booking),
                })
                .collect(),
        }
    }
}
