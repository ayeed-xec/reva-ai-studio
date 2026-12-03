use serde::{Deserialize, Serialize};
use time::OffsetDateTime;

use crate::people::Person;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(transparent)]
pub(crate) struct Bounded<const MIN: u16, const MAX: u16>(u16);

impl<const MIN: u16, const MAX: u16> Bounded<MIN, MAX> {
    const RANGE: SettingRange = SettingRange { min: MIN, max: MAX };

    const fn fixed<const VALUE: u16>() -> Self {
        const { assert!(MIN <= VALUE && VALUE <= MAX) };
        Self(VALUE)
    }

    fn new(setting: &'static str, value: i64) -> Result<Self, InvalidSetting> {
        u16::try_from(value)
            .ok()
            .filter(|candidate| (MIN..=MAX).contains(candidate))
            .map(Self)
            .ok_or(InvalidSetting::OutOfRange {
                setting,
                min: MIN,
                max: MAX,
                value,
            })
    }

    pub(crate) fn get(self) -> u16 {
        self.0
    }
}

type InFlightRequests = Bounded<1, 8>;
type InputTokens = Bounded<128, 8192>;
type OutputTokens = Bounded<16, 4096>;
type GroupSize = Bounded<1, 100>;
type CpuCores = Bounded<1, 8>;
type MemoryGib = Bounded<1, 32>;
type RetentionDays = Bounded<1, 365>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct SettingRange {
    min: u16,
    max: u16,
}

const LONGEST_CONTACT: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub(crate) enum InvalidSetting {
    #[error(
        "{setting} must be between {min} and {max}, not {value}. Enter a value in that range and save again."
    )]
    OutOfRange {
        setting: &'static str,
        min: u16,
        max: u16,
        value: i64,
    },
    #[error(
        "The administrators' contact is longer than {LONGEST_CONTACT} characters. Give a shorter email address or room and save again."
    )]
    ContactTooLong,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct PlatformSettings {
    pub(crate) student_in_flight_requests: InFlightRequests,
    pub(crate) student_max_input_tokens: InputTokens,
    pub(crate) student_max_output_tokens: OutputTokens,
    pub(crate) class_group_size: GroupSize,
    pub(crate) notebook_cpu_cores: CpuCores,
    pub(crate) notebook_memory_gib: MemoryGib,
    pub(crate) students_train_on_gpu: bool,
    pub(crate) prompt_retention_days: RetentionDays,
    pub(crate) admin_contact: String,
}

impl Default for PlatformSettings {
    fn default() -> Self {
        Self {
            student_in_flight_requests: InFlightRequests::fixed::<1>(),
            student_max_input_tokens: InputTokens::fixed::<512>(),
            student_max_output_tokens: OutputTokens::fixed::<512>(),
            class_group_size: GroupSize::fixed::<20>(),
            notebook_cpu_cores: CpuCores::fixed::<2>(),
            notebook_memory_gib: MemoryGib::fixed::<4>(),
            students_train_on_gpu: false,
            prompt_retention_days: RetentionDays::fixed::<30>(),
            admin_contact: String::new(),
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SettingsForm {
    pub(crate) student_in_flight_requests: i64,
    pub(crate) student_max_input_tokens: i64,
    pub(crate) student_max_output_tokens: i64,
    pub(crate) class_group_size: i64,
    pub(crate) notebook_cpu_cores: i64,
    pub(crate) notebook_memory_gib: i64,
    pub(crate) students_train_on_gpu: bool,
    pub(crate) prompt_retention_days: i64,
    #[serde(default)]
    pub(crate) admin_contact: String,
}

impl TryFrom<SettingsForm> for PlatformSettings {
    type Error = InvalidSetting;

    fn try_from(form: SettingsForm) -> Result<Self, InvalidSetting> {
        Ok(Self {
            student_in_flight_requests: Bounded::new(
                "Requests in flight per student",
                form.student_in_flight_requests,
            )?,
            student_max_input_tokens: Bounded::new(
                "Input cap per request",
                form.student_max_input_tokens,
            )?,
            student_max_output_tokens: Bounded::new(
                "Output cap per request",
                form.student_max_output_tokens,
            )?,
            class_group_size: Bounded::new("Class group size", form.class_group_size)?,
            notebook_cpu_cores: Bounded::new("Notebook CPU cores", form.notebook_cpu_cores)?,
            notebook_memory_gib: Bounded::new("Notebook memory", form.notebook_memory_gib)?,
            students_train_on_gpu: form.students_train_on_gpu,
            prompt_retention_days: Bounded::new("Prompt retention", form.prompt_retention_days)?,
            admin_contact: contact(&form.admin_contact)?,
        })
    }
}

fn contact(text: &str) -> Result<String, InvalidSetting> {
    let contact = text.trim();
    if contact.chars().count() > LONGEST_CONTACT {
        return Err(InvalidSetting::ContactTooLong);
    }
    Ok(contact.to_owned())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct SettingRanges {
    student_in_flight_requests: SettingRange,
    student_max_input_tokens: SettingRange,
    student_max_output_tokens: SettingRange,
    class_group_size: SettingRange,
    notebook_cpu_cores: SettingRange,
    notebook_memory_gib: SettingRange,
    prompt_retention_days: SettingRange,
}

const RANGES: SettingRanges = SettingRanges {
    student_in_flight_requests: InFlightRequests::RANGE,
    student_max_input_tokens: InputTokens::RANGE,
    student_max_output_tokens: OutputTokens::RANGE,
    class_group_size: GroupSize::RANGE,
    notebook_cpu_cores: CpuCores::RANGE,
    notebook_memory_gib: MemoryGib::RANGE,
    prompt_retention_days: RetentionDays::RANGE,
};

#[derive(Clone, Debug, Serialize)]
pub(crate) struct SettingsChange {
    pub(crate) by: Person,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) at: OffsetDateTime,
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct SettingsView {
    settings: PlatformSettings,
    ranges: SettingRanges,
    changed: Option<SettingsChange>,
}

impl SettingsView {
    pub(crate) fn new(settings: PlatformSettings, changed: Option<SettingsChange>) -> Self {
        Self {
            settings,
            ranges: RANGES,
            changed,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form() -> SettingsForm {
        SettingsForm {
            student_in_flight_requests: 2,
            student_max_input_tokens: 2048,
            student_max_output_tokens: 256,
            class_group_size: 25,
            notebook_cpu_cores: 1,
            notebook_memory_gib: 2,
            students_train_on_gpu: true,
            prompt_retention_days: 14,
            admin_contact: "  ailab@example.edu, Room 101  ".to_owned(),
        }
    }

    #[test]
    fn accepts_values_inside_every_range() -> Result<(), InvalidSetting> {
        let settings = PlatformSettings::try_from(form())?;

        assert_eq!(settings.student_max_input_tokens.get(), 2048);
        assert_eq!(settings.prompt_retention_days.get(), 14);
        assert!(settings.students_train_on_gpu);
        assert_eq!(settings.admin_contact, "ailab@example.edu, Room 101");
        Ok(())
    }

    #[test]
    fn refuses_a_contact_longer_than_a_line() {
        assert_eq!(
            PlatformSettings::try_from(SettingsForm {
                admin_contact: "a".repeat(201),
                ..form()
            }),
            Err(InvalidSetting::ContactTooLong)
        );
    }

    #[test]
    fn accepts_both_ends_of_a_range() {
        assert!(
            PlatformSettings::try_from(SettingsForm {
                class_group_size: 1,
                ..form()
            })
            .is_ok()
        );
        assert!(
            PlatformSettings::try_from(SettingsForm {
                class_group_size: 100,
                ..form()
            })
            .is_ok()
        );
    }

    #[test]
    fn names_the_setting_and_its_range_when_a_value_is_outside_it() {
        let refused = PlatformSettings::try_from(SettingsForm {
            student_in_flight_requests: 12,
            ..form()
        });

        assert_eq!(
            refused.map_err(|error| error.to_string()),
            Err("Requests in flight per student must be between 1 and 8, not 12. Enter a value in that range and save again.".to_owned())
        );
    }

    #[test]
    fn refuses_negative_and_oversized_numbers() {
        assert!(
            PlatformSettings::try_from(SettingsForm {
                notebook_cpu_cores: -1,
                ..form()
            })
            .is_err()
        );
        assert!(
            PlatformSettings::try_from(SettingsForm {
                student_max_input_tokens: 70_000,
                ..form()
            })
            .is_err()
        );
    }
}
