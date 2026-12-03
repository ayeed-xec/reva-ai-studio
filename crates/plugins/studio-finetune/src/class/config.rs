use std::num::{NonZeroU16, NonZeroU32};

use studio_compute::names::ResourceName;
use studio_ports::gpu::NodeName;
use time::UtcOffset;

use crate::config::{ClassPoolError, StudentPoolConfig};
use crate::template::BaseModel;

pub(crate) const MAX_PARAMETERS_MILLIONS: u32 = 1_000;
const MIB_PER_GIB: u32 = 1_024;
const BYTES_PER_KIB: usize = 1_024;
const DATASET_LIMIT_KIB: u32 = 1_024;

#[derive(Clone, Debug)]
pub(crate) struct ClassPool {
    pub(crate) node: NodeName,
    pub(crate) resource: ResourceName,
    pub(crate) slices: NonZeroU16,
    pub(crate) slice_memory_gib: NonZeroU32,
    pub(crate) budget_mib: u32,
    pub(crate) runs_per_slice: NonZeroU32,
    pub(crate) run_minutes: NonZeroU32,
    pub(crate) max_steps: NonZeroU32,
    pub(crate) daily_minutes: NonZeroU32,
    pub(crate) runner_command: Vec<String>,
    pub(crate) runner_memory_mib: NonZeroU32,
    pub(crate) dataset_max_bytes: usize,
    pub(crate) offset: UtcOffset,
    pub(crate) models: Vec<BaseModel>,
}

impl ClassPool {
    pub(crate) fn new(
        config: StudentPoolConfig,
        catalogue: &[BaseModel],
        has_artefact_claim: bool,
    ) -> Result<Self, ClassPoolError> {
        let invalid = |field| move |source| ClassPoolError::Invalid { field, source };
        if !has_artefact_claim {
            return Err(ClassPoolError::NoArtefactClaim);
        }
        if config.runner_command.is_empty() {
            return Err(ClassPoolError::EmptyRunnerCommand);
        }
        if config.budget_gib > config.slice_memory_gib {
            return Err(ClassPoolError::BudgetAboveSlice {
                budget: config.budget_gib.get(),
                slice: config.slice_memory_gib.get(),
            });
        }
        if config.dataset_max_kib.get() > DATASET_LIMIT_KIB {
            return Err(ClassPoolError::DatasetLimit {
                limit: DATASET_LIMIT_KIB,
            });
        }
        let offset = parse_offset(&config.utc_offset)
            .ok_or_else(|| ClassPoolError::Offset(config.utc_offset.clone()))?;
        Ok(Self {
            node: NodeName::new(config.node).map_err(invalid("node"))?,
            resource: ResourceName::new(config.slice_resource)
                .map_err(invalid("slice_resource"))?,
            slices: config.slices,
            slice_memory_gib: config.slice_memory_gib,
            budget_mib: config.budget_gib.get().saturating_mul(MIB_PER_GIB),
            runs_per_slice: config.runs_per_slice,
            run_minutes: config.run_minutes,
            max_steps: config.max_steps,
            daily_minutes: config.daily_minutes,
            runner_command: config.runner_command,
            runner_memory_mib: config.runner_memory_mib,
            dataset_max_bytes: usize::try_from(config.dataset_max_kib.get())
                .unwrap_or(usize::MAX)
                .saturating_mul(BYTES_PER_KIB),
            offset,
            models: class_models(config.models, catalogue)?,
        })
    }

    pub(crate) fn model(&self, id: &str) -> Option<&BaseModel> {
        self.models.iter().find(|model| model.name.as_str() == id)
    }
}

fn class_models(
    chosen: Vec<String>,
    catalogue: &[BaseModel],
) -> Result<Vec<BaseModel>, ClassPoolError> {
    if chosen.is_empty() {
        return Err(ClassPoolError::NoModels);
    }
    chosen
        .into_iter()
        .map(|id| {
            let model = catalogue
                .iter()
                .find(|model| model.name.as_str() == id)
                .ok_or_else(|| ClassPoolError::UnknownModel(id.clone()))?;
            if model.parameters_millions.get() > MAX_PARAMETERS_MILLIONS {
                return Err(ClassPoolError::ModelTooLarge {
                    model: id,
                    parameters_millions: model.parameters_millions.get(),
                    limit: MAX_PARAMETERS_MILLIONS,
                });
            }
            Ok(model.clone())
        })
        .collect()
}

fn parse_offset(text: &str) -> Option<UtcOffset> {
    let format = time::format_description::parse_borrowed::<2>(
        "[offset_hour sign:mandatory]:[offset_minute]",
    )
    .ok()?;
    UtcOffset::parse(text, &format).ok()
}
