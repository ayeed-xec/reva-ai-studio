use crate::template::Template;

const RUNTIME_OVERHEAD_MIB: u64 = 1_024;
const QUANTISED_MIB_PER_BILLION: u64 = 717;
const HALF_PRECISION_MIB_PER_BILLION: u64 = 2_048;
const FULL_TRAINING_MIB_PER_BILLION: u64 = 16_384;
const ADAPTER_PARAMETERS_PER_RANK_DIVISOR: u64 = 87;
const ACTIVATION_BASE_MIB: u64 = 614;
const ACTIVATION_MIB_PER_BILLION: u64 = 1_229;
const TOKENS_PER_ACTIVATION_UNIT: u64 = 1_024;
const MARGIN_NUMERATOR: u64 = 6;
const MARGIN_DENOMINATOR: u64 = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Recipe {
    pub(crate) parameters_millions: u32,
    pub(crate) template: Template,
    pub(crate) lora_rank: u32,
    pub(crate) micro_batch: u32,
    pub(crate) seq_len: u32,
}

pub(crate) fn vram_mib(recipe: &Recipe) -> u32 {
    let millions = u64::from(recipe.parameters_millions);
    let per_billion = match recipe.template {
        Template::Qlora => QUANTISED_MIB_PER_BILLION,
        Template::Lora => HALF_PRECISION_MIB_PER_BILLION,
        Template::Full => FULL_TRAINING_MIB_PER_BILLION,
    };
    let weights = millions * per_billion / 1_000;
    let adapters = if recipe.template == Template::Full {
        0
    } else {
        millions * u64::from(recipe.lora_rank) / ADAPTER_PARAMETERS_PER_RANK_DIVISOR
    };
    let tokens = u64::from(recipe.micro_batch) * u64::from(recipe.seq_len);
    let per_unit = ACTIVATION_BASE_MIB + millions * ACTIVATION_MIB_PER_BILLION / 1_000;
    let activations = tokens * per_unit / TOKENS_PER_ACTIVATION_UNIT;
    let total = (RUNTIME_OVERHEAD_MIB + weights + adapters + activations) * MARGIN_NUMERATOR
        / MARGIN_DENOMINATOR;
    u32::try_from(total).unwrap_or(u32::MAX)
}

#[cfg(test)]
mod tests {
    use super::{Recipe, vram_mib};
    use crate::template::Template;

    const GIB: u32 = 1_024;

    fn recipe(parameters_millions: u32, template: Template) -> Recipe {
        Recipe {
            parameters_millions,
            template,
            lora_rank: 16,
            micro_batch: 2,
            seq_len: 1_024,
        }
    }

    fn assert_between(recipe: &Recipe, low_gib: u32, high_gib: u32) {
        let mib = vram_mib(recipe);
        assert!(
            (low_gib * GIB..=high_gib * GIB).contains(&mib),
            "{recipe:?} needs {mib} MiB, expected {low_gib} to {high_gib} GiB"
        );
    }

    #[test]
    fn half_a_billion_parameters_in_qlora_need_three_to_five_gigabytes() {
        assert_between(&recipe(494, Template::Qlora), 3, 5);
    }

    #[test]
    fn one_billion_parameters_in_qlora_need_five_to_eight_gigabytes() {
        assert_between(&recipe(1_000, Template::Qlora), 5, 8);
        assert_between(&recipe(1_236, Template::Qlora), 5, 8);
    }

    #[test]
    fn one_billion_parameters_in_sixteen_bit_lora_need_eight_to_twelve_gigabytes() {
        assert_between(&recipe(1_000, Template::Lora), 8, 12);
        assert_between(&recipe(1_236, Template::Lora), 8, 12);
    }

    #[test]
    fn eight_billion_parameters_in_full_fine_tuning_need_far_more_than_one_gpu_share() {
        assert_between(&recipe(8_030, Template::Full), 160, 200);
    }

    #[test]
    fn longer_sequences_bigger_batches_and_higher_ranks_need_more_memory() {
        let base = recipe(494, Template::Qlora);
        let longer = Recipe {
            seq_len: 2_048,
            ..base
        };
        let bigger = Recipe {
            micro_batch: 4,
            ..base
        };
        let richer = Recipe {
            lora_rank: 64,
            ..base
        };
        for heavier in [longer, bigger, richer] {
            assert!(vram_mib(&heavier) > vram_mib(&base), "{heavier:?}");
        }
    }
}
