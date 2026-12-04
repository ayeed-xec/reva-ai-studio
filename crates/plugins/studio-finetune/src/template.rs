use std::fmt;
use std::num::NonZeroU32;

use serde::{Deserialize, Serialize};
use studio_ports::value::InvalidValue;

const LORA_RANKS: [u32; 5] = [4, 8, 16, 32, 64];
const MAX_EPOCHS: u32 = 10;
const MAX_PATH_CHARS: usize = 200;
const PATH_RULE: &str = "it must be 1 to 200 characters of '/'-separated parts, each starting with a letter or digit and holding only letters, digits, '-', '_' or '.'";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, sqlx::Type)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "finetune_template", rename_all = "lowercase")]
pub enum Template {
    Lora,
    Qlora,
    Full,
}

impl Template {
    pub const ALL: [Self; 2] = [Self::Lora, Self::Qlora];
    pub const AIDAPTIV: [Self; 2] = [Self::Lora, Self::Full];

    pub fn id(self) -> &'static str {
        match self {
            Self::Lora => "lora",
            Self::Qlora => "qlora",
            Self::Full => "full",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Lora => "LoRA",
            Self::Qlora => "QLoRA",
            Self::Full => "Full fine-tune",
        }
    }

    pub fn summary(self) -> &'static str {
        match self {
            Self::Lora => {
                "Trains low-rank adapters on a 16-bit copy of the base model. Fastest, and the default for models that fit the GPU share."
            }
            Self::Qlora => {
                "Trains low-rank adapters on a 4-bit quantised copy of the base model. Uses about a third of the GPU memory, at some cost in speed."
            }
            Self::Full => {
                "Updates every weight of the model and saves a complete new copy. Needs aiDAPTIV for all but the smallest models."
            }
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LoraRank(u32);

impl LoraRank {
    pub fn new(rank: u32) -> Result<Self, InvalidValue> {
        if LORA_RANKS.contains(&rank) {
            Ok(Self(rank))
        } else {
            Err(InvalidValue::new(
                "LoRA rank",
                rank.to_string(),
                "choose 4, 8, 16, 32 or 64",
            ))
        }
    }

    pub fn get(self) -> u32 {
        self.0
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Epochs(NonZeroU32);

impl Epochs {
    pub fn new(epochs: u32) -> Result<Self, InvalidValue> {
        NonZeroU32::new(epochs)
            .filter(|epochs| epochs.get() <= MAX_EPOCHS)
            .map(Self)
            .ok_or_else(|| {
                InvalidValue::new(
                    "number of epochs",
                    epochs.to_string(),
                    "choose 1 to 10 epochs",
                )
            })
    }

    pub fn get(self) -> u32 {
        self.0.get()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct ModelName(String);

impl ModelName {
    pub fn new(value: impl Into<String>) -> Result<Self, InvalidValue> {
        let value = value.into();
        require_catalogue_path("base model", &value)?;
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ModelName {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DatasetName(String);

impl DatasetName {
    pub fn new(value: impl Into<String>) -> Result<Self, InvalidValue> {
        let value = value.into();
        require_catalogue_path("dataset", &value)?;
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct BaseModel {
    pub name: ModelName,
    pub label: String,
    pub parameters_millions: NonZeroU32,
}

fn require_catalogue_path(kind: &'static str, value: &str) -> Result<(), InvalidValue> {
    let part_is_plain = |part: &str| {
        part.bytes()
            .next()
            .is_some_and(|first| first.is_ascii_alphanumeric())
            && part
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
    };
    if value.chars().count() <= MAX_PATH_CHARS && value.split('/').all(part_is_plain) {
        Ok(())
    } else {
        Err(InvalidValue::new(kind, value, PATH_RULE))
    }
}
