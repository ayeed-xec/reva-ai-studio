use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::aidaptiv::config::{TrainingConfig, is_word};
use crate::config::DATASET_ROOT;
use crate::domain::ArtefactKind;
use crate::run::RunId;
use crate::template::{BaseModel, DatasetName, Epochs, LoraRank, Template};

pub(crate) const CONFIG_DIR: &str = "/tmp/reva-aidaptiv";
pub(crate) const OFFLOAD_ROOT: &str = "/data/offload";
const DATASET_KEY: &str = "reva_dataset";
const SEQ_LENGTHS: [u32; 5] = [512, 1_024, 2_048, 4_096, 8_192];
const DEFAULT_SEQ_LEN: u32 = 2_048;
const MOST_PROMPT_CHARS: usize = 2_000;
const MOST_RAG_KEYS: usize = 8;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Strategy {
    Qa,
    Rag,
    Pretrain,
}

impl Strategy {
    fn name(self) -> &'static str {
        match self {
            Self::Qa => "QA",
            Self::Rag => "RAG",
            Self::Pretrain => "Pretrain",
        }
    }
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct DataRecipe {
    pub(crate) strategy: Strategy,
    #[serde(default)]
    pub(crate) question_key: Option<String>,
    #[serde(default)]
    pub(crate) answer_key: Option<String>,
    #[serde(default)]
    pub(crate) rag_keys: Vec<String>,
    #[serde(default)]
    pub(crate) text_key: Option<String>,
    #[serde(default)]
    pub(crate) system_prompt: Option<String>,
    #[serde(default)]
    pub(crate) user_prompt: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum DataPlan {
    Questions {
        rag_keys: Vec<String>,
        question_key: String,
        answer_key: String,
        system_prompt: String,
        user_prompt: String,
    },
    Text {
        text_key: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SeqLen(u32);

impl SeqLen {
    pub(crate) fn new(value: Option<u32>) -> Result<Self, String> {
        let value = value.unwrap_or(DEFAULT_SEQ_LEN);
        if SEQ_LENGTHS.contains(&value) {
            Ok(Self(value))
        } else {
            Err(format!(
                "{value} is not an offered sequence length. Choose 512, 1024, 2048, 4096 or 8192 tokens."
            ))
        }
    }

    pub(crate) fn get(self) -> u32 {
        self.0
    }
}

impl DataRecipe {
    pub(crate) fn plan(&self) -> Result<DataPlan, String> {
        let key = |given: &Option<String>, fallback: &str, what: &str| {
            let key = given.as_deref().unwrap_or(fallback).trim().to_owned();
            if is_word(&key) {
                Ok(key)
            } else {
                Err(format!(
                    "The {what} column name {key:?} may hold only letters, digits, '_', '-' and '.', up to 64 characters."
                ))
            }
        };
        if self.strategy == Strategy::Pretrain {
            return Ok(DataPlan::Text {
                text_key: key(&self.text_key, "text", "text")?,
            });
        }
        let rag_keys = match self.strategy {
            Strategy::Rag if self.rag_keys.is_empty() => vec!["context".to_owned()],
            Strategy::Rag => self.rag_keys.clone(),
            _ => Vec::new(),
        };
        if rag_keys.len() > MOST_RAG_KEYS {
            return Err(format!(
                "Name at most {MOST_RAG_KEYS} context columns for a RAG dataset."
            ));
        }
        let rag_keys = rag_keys
            .iter()
            .map(|rag| key(&Some(rag.clone()), "context", "context"))
            .collect::<Result<Vec<_>, _>>()?;
        let wanted = if rag_keys.is_empty() {
            "{question}"
        } else {
            "{rag}\n\n{question}"
        };
        let user_prompt = self
            .user_prompt
            .clone()
            .unwrap_or_else(|| wanted.to_owned());
        let system_prompt = self
            .system_prompt
            .clone()
            .unwrap_or_else(|| "You are a helpful assistant.".to_owned());
        check_prompt("system prompt", &system_prompt, &[])?;
        let placeholders: &[&str] = if rag_keys.is_empty() {
            &["{question}"]
        } else {
            &["{question}", "{rag}"]
        };
        check_prompt("user prompt", &user_prompt, placeholders)?;
        Ok(DataPlan::Questions {
            rag_keys,
            question_key: key(&self.question_key, "question", "question")?,
            answer_key: key(&self.answer_key, "answer", "answer")?,
            system_prompt,
            user_prompt,
        })
    }
}

fn check_prompt(what: &str, prompt: &str, placeholders: &[&str]) -> Result<(), String> {
    if prompt.chars().count() > MOST_PROMPT_CHARS {
        return Err(format!(
            "The {what} is too long; keep it under {MOST_PROMPT_CHARS} characters."
        ));
    }
    if prompt
        .chars()
        .any(|character| character.is_control() && character != '\n' && character != '\t')
    {
        return Err(format!(
            "The {what} holds a control character; use plain text and new lines only."
        ));
    }
    if let Some(missing) = placeholders
        .iter()
        .find(|wanted| !prompt.contains(**wanted))
    {
        return Err(format!(
            "The {what} must contain {missing}, where each example's text goes."
        ));
    }
    let mut rest = prompt;
    while let Some(open) = rest.find('{') {
        let after = &rest[open..];
        if !placeholders.iter().any(|known| after.starts_with(known)) {
            return Err(format!(
                "The {what} may use only {} in braces.",
                if placeholders.is_empty() {
                    "no placeholders".to_owned()
                } else {
                    placeholders.join(" and ")
                }
            ));
        }
        rest = &after[1..];
    }
    Ok(())
}

pub(crate) struct Plan<'a> {
    pub(crate) run: RunId,
    pub(crate) model: &'a BaseModel,
    pub(crate) dataset: &'a DatasetName,
    pub(crate) method: Template,
    pub(crate) rank: LoraRank,
    pub(crate) epochs: Epochs,
    pub(crate) seq_len: SeqLen,
    pub(crate) data: &'a DataPlan,
    pub(crate) artefact_root: &'a str,
    pub(crate) training: &'a TrainingConfig,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Files {
    pub(crate) env: String,
    pub(crate) exp: String,
    pub(crate) dataset: String,
}

impl Plan<'_> {
    pub(crate) fn data_path(&self) -> String {
        format!("{DATASET_ROOT}/{}", self.dataset.as_str())
    }

    pub(crate) fn offload_dir(&self) -> String {
        format!("{OFFLOAD_ROOT}/{}", self.run)
    }

    pub(crate) fn output_dir(&self) -> String {
        let kind = if self.method == Template::Full {
            ArtefactKind::Weights
        } else {
            ArtefactKind::Checkpoints
        };
        self.run.artefact(self.artefact_root, kind)
    }

    pub(crate) fn files(&self) -> Files {
        Files {
            env: text(&self.env()),
            exp: text(&self.exp()),
            dataset: text(&self.dataset()),
        }
    }

    fn env(&self) -> Value {
        json!({
            "path_settings": {
                "model_name_or_path": self.model.name.as_str(),
                "train_data_path": [format!("{CONFIG_DIR}/dataset.yaml")],
                "val_data_path": null,
                "nvme_path": self.offload_dir(),
                "output_dir": self.output_dir(),
                "log_name": format!("{}/aidaptiv.log", self.run.output(self.artefact_root)),
                "optimizer_path": null,
                "multi_node_env_path": null,
                "lora": {
                    "lora_weight": null,
                    "lora_optimizer": null,
                    "lora_output_dir": self.run.artefact(self.artefact_root, ArtefactKind::Adapter),
                },
            },
        })
    }

    fn exp(&self) -> Value {
        let training = self.training;
        let lora = self.method != Template::Full;
        json!({
            "process_settings": {
                "num_gpus": 1,
                "specify_gpus": null,
                "master_port": training.master_port.get(),
                "multi_node_settings": { "enable": false, "master_addr": null },
            },
            "run_settings": {
                "task_type": "text-generation",
                "task_mode": "train",
                "per_device_train_batch_size": training.per_device_batch_size.get(),
                "per_update_total_batch_size": training.total_batch_size.get(),
                "num_train_epochs": self.epochs.get(),
                "max_iter": null,
                "max_seq_len": self.seq_len.get(),
                "triton": false,
                "weight_file_format": training.weight_file_format,
                "from_config": false,
                "precision_mode": training.precision_mode,
                "enable_save_optimizer_state": false,
                "lr_scheduler": {
                    "mode": training.lr_scheduler,
                    "learning_rate": training.learning_rate,
                },
                "optimizer": {
                    "beta1": 0.9,
                    "beta2": 0.999,
                    "eps": 1e-8,
                    "weight_decay": 0.0,
                },
                "lora": {
                    "enable_lora": lora,
                    "lora_rank": self.rank.get(),
                    "lora_alpha": self.rank.get() * 2,
                    "lora_task_type": "CAUSAL_LM",
                    "lora_target_modules": training.lora_target_modules,
                },
            },
        })
    }

    fn dataset(&self) -> Value {
        let mut entry = json!({
            "data_path": self.data_path(),
            "exp_type": "train",
        });
        match self.data {
            DataPlan::Text { text_key } => {
                entry["strategy"] = json!(Strategy::Pretrain.name());
                entry["text"] = json!(text_key);
            }
            DataPlan::Questions {
                rag_keys,
                question_key,
                answer_key,
                system_prompt,
                user_prompt,
            } => {
                let strategy = if rag_keys.is_empty() {
                    Strategy::Qa
                } else {
                    Strategy::Rag
                };
                entry["strategy"] = json!(strategy.name());
                entry["system_prompt"] = json!(system_prompt);
                entry["user_prompt"] = json!(user_prompt);
                entry["question_key"] = json!(question_key);
                entry["answer_key"] = json!(answer_key);
                entry["label_key"] = json!(answer_key);
                if !rag_keys.is_empty() {
                    entry["rag_key"] = json!(rag_keys);
                }
            }
        }
        json!({ DATASET_KEY: entry })
    }
}

fn text(value: &Value) -> String {
    let mut out = String::new();
    block(value, 0, &mut out);
    out
}

fn block(value: &Value, depth: usize, out: &mut String) {
    let pad = "  ".repeat(depth);
    match value {
        Value::Object(map) if !map.is_empty() => {
            for (key, item) in map {
                out.push_str(&pad);
                out.push_str(key);
                out.push(':');
                nested(item, depth, out);
            }
        }
        Value::Array(items) if !items.is_empty() => {
            for item in items {
                out.push_str(&pad);
                out.push('-');
                nested(item, depth, out);
            }
        }
        other => {
            out.push_str(&pad);
            out.push_str(&scalar(other));
            out.push('\n');
        }
    }
}

fn nested(item: &Value, depth: usize, out: &mut String) {
    match item {
        Value::Object(map) if !map.is_empty() => {
            out.push('\n');
            block(item, depth + 1, out);
        }
        Value::Array(items) if !items.is_empty() => {
            out.push('\n');
            block(item, depth + 1, out);
        }
        other => {
            out.push(' ');
            out.push_str(&scalar(other));
            out.push('\n');
        }
    }
}

fn scalar(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(flag) => flag.to_string(),
        Value::Number(number) if number.is_f64() => {
            let decimal = number.as_f64().unwrap_or_default().to_string();
            if decimal.contains('.') {
                decimal
            } else {
                format!("{decimal}.0")
            }
        }
        Value::Number(number) => number.to_string(),
        Value::String(text) => Value::String(text.clone()).to_string(),
        Value::Array(_) => "[]".to_owned(),
        Value::Object(_) => "{}".to_owned(),
    }
}

pub(crate) fn artefacts(method: Template, succeeded: bool) -> &'static [ArtefactKind] {
    match (method, succeeded) {
        (Template::Full, _) => &[ArtefactKind::Weights],
        (_, true) => &[ArtefactKind::Adapter, ArtefactKind::Checkpoints],
        (_, false) => &[ArtefactKind::Checkpoints],
    }
}
