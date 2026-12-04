use serde::{Deserialize, Serialize};
use serde_json::Value;

const GIB: u64 = 1_024 * 1_024 * 1_024;
const TOKENIZER_FILES: [&str; 5] = [
    "tokenizer.json",
    "tokenizer.model",
    "tokenizer_config.json",
    "vocab.json",
    "tiktoken.model",
];
const SAFETENSORS: &str = ".safetensors";
const PICKLED: [&str; 3] = [".bin", ".pt", ".pth"];
const SKIPPED_FOLDERS: [&str; 2] = ["original/", "onnx/"];
const KEPT_EXTENSIONS: [&str; 7] = [
    ".json",
    ".safetensors",
    ".model",
    ".txt",
    ".jinja",
    ".tiktoken",
    ".md",
];

pub const SUPPORTED_ARCHITECTURES: [&str; 32] = [
    "BaichuanForCausalLM",
    "BloomForCausalLM",
    "CohereForCausalLM",
    "DeepseekV2ForCausalLM",
    "DeepseekV3ForCausalLM",
    "ExaoneForCausalLM",
    "FalconForCausalLM",
    "GPT2LMHeadModel",
    "GPTBigCodeForCausalLM",
    "GPTNeoXForCausalLM",
    "Gemma2ForCausalLM",
    "Gemma3ForCausalLM",
    "GemmaForCausalLM",
    "GptOssForCausalLM",
    "GraniteForCausalLM",
    "InternLM2ForCausalLM",
    "LlamaForCausalLM",
    "MiniCPMForCausalLM",
    "MistralForCausalLM",
    "MixtralForCausalLM",
    "OLMoForCausalLM",
    "Olmo2ForCausalLM",
    "OPTForCausalLM",
    "Phi3ForCausalLM",
    "PhiForCausalLM",
    "Qwen2ForCausalLM",
    "Qwen2MoeForCausalLM",
    "Qwen3ForCausalLM",
    "Qwen3MoeForCausalLM",
    "StableLmForCausalLM",
    "Starcoder2ForCausalLM",
    "Gemma3ForConditionalGeneration",
];

pub const EMBEDDING_ARCHITECTURES: [&str; 3] = ["BertModel", "RobertaModel", "XLMRobertaModel"];

pub fn is_embedding(architecture: Option<&str>) -> bool {
    architecture.is_some_and(|name| EMBEDDING_ARCHITECTURES.contains(&name))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ModelFile {
    pub path: String,
    pub bytes: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Check {
    pub label: String,
    pub ok: bool,
    pub detail: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Inspection {
    pub architecture: Option<String>,
    pub total_bytes: u64,
    pub gpu_gib: u32,
    pub checks: Vec<Check>,
}

impl Inspection {
    pub fn passed(&self) -> bool {
        self.checks.iter().all(|check| check.ok)
    }
}

pub struct Limits {
    pub max_bytes: u64,
    pub gpu_gib: u32,
}

pub fn wanted(path: &str, all: &[&str]) -> bool {
    let lower = path.to_ascii_lowercase();
    if SKIPPED_FOLDERS
        .iter()
        .any(|folder| lower.starts_with(folder))
    {
        return false;
    }
    if PICKLED.iter().any(|extension| lower.ends_with(extension)) {
        return !all
            .iter()
            .any(|other| other.to_ascii_lowercase().ends_with(SAFETENSORS));
    }
    KEPT_EXTENSIONS
        .iter()
        .any(|extension| lower.ends_with(extension))
        || lower.starts_with("license")
}

pub fn weight_bytes(files: &[ModelFile]) -> u64 {
    let safetensors: u64 = files
        .iter()
        .filter(|file| file.path.to_ascii_lowercase().ends_with(SAFETENSORS))
        .map(|file| file.bytes)
        .sum();
    if safetensors > 0 {
        return safetensors;
    }
    files
        .iter()
        .filter(|file| {
            let lower = file.path.to_ascii_lowercase();
            PICKLED.iter().any(|extension| lower.ends_with(extension))
        })
        .map(|file| file.bytes)
        .sum()
}

pub fn gpu_gib_needed(weights: u64) -> u32 {
    let with_headroom = weights.saturating_mul(6) / 5;
    let gib = with_headroom.div_ceil(GIB).saturating_add(2);
    u32::try_from(gib).unwrap_or(u32::MAX)
}

fn check(label: &str, ok: bool, detail: String) -> Check {
    Check {
        label: label.to_owned(),
        ok,
        detail,
    }
}

pub fn inspect(files: &[ModelFile], config: Option<&[u8]>, limits: &Limits) -> Inspection {
    let total_bytes: u64 = files.iter().map(|file| file.bytes).sum();
    let named = |name: &str| files.iter().any(|file| file.path == name);
    let mut checks = Vec::new();
    let parsed: Option<Value> = config.and_then(|bytes| serde_json::from_slice(bytes).ok());
    let has_config = "The model has a config.json";
    checks.push(match (config, &parsed) {
        (None, _) => check(
            has_config,
            false,
            "There is no config.json at the top of the model's files. Add the files exactly as they are on Hugging Face.".to_owned(),
        ),
        (Some(_), None) => check(has_config, false, "config.json is not readable JSON.".to_owned()),
        (Some(_), Some(_)) => check(has_config, true, "Found and read.".to_owned()),
    });
    let architecture = parsed
        .as_ref()
        .and_then(|config| config["architectures"].as_array())
        .and_then(|list| list.first())
        .and_then(Value::as_str)
        .map(str::to_owned);
    let own_code = parsed
        .as_ref()
        .is_some_and(|config| !config["auto_map"].is_null());
    let runs = "The model runs on vLLM";
    checks.push(match (&architecture, own_code) {
        (_, true) => check(
            runs,
            false,
            "The model needs its own Python code to load (auto_map in config.json), which the studio does not run.".to_owned(),
        ),
        (Some(name), false) if SUPPORTED_ARCHITECTURES.contains(&name.as_str()) => {
            check(runs, true, format!("{name} is a supported model type."))
        }
        (Some(name), false) if EMBEDDING_ARCHITECTURES.contains(&name.as_str()) => check(
            runs,
            true,
            format!("{name} is a supported embedding model: it turns text into vectors for search, not chat."),
        ),
        (Some(name), false) => check(
            runs,
            false,
            format!("{name} is not a model type the studio can serve. Choose a chat model such as a Llama, Qwen, Mistral, Gemma or Phi model, or a BERT-style embedding model."),
        ),
        (None, false) => check(
            runs,
            false,
            "config.json does not say which model type this is (architectures).".to_owned(),
        ),
    });
    let tokenizer = TOKENIZER_FILES.iter().any(|name| named(name));
    checks.push(check(
        "The model has a tokenizer",
        tokenizer,
        if tokenizer {
            "Found the tokenizer files.".to_owned()
        } else {
            "There is no tokenizer.json, tokenizer.model or tokenizer_config.json. Add the tokenizer files from the model's page.".to_owned()
        },
    ));
    let weights = weight_bytes(files);
    checks.push(check(
        "The model has its weights",
        weights > 0,
        if weights > 0 {
            format!("{} of weights.", size_text(weights))
        } else {
            "There are no .safetensors or .bin weight files.".to_owned()
        },
    ));
    checks.push(check(
        "The model is within the size limit",
        total_bytes <= limits.max_bytes,
        format!(
            "{} of {} allowed.",
            size_text(total_bytes),
            size_text(limits.max_bytes)
        ),
    ));
    let gpu_gib = gpu_gib_needed(weights);
    checks.push(check(
        "The model fits on a booked GPU share",
        gpu_gib <= limits.gpu_gib,
        format!(
            "Needs about {gpu_gib} GB of GPU memory; a booked share has {} GB.",
            limits.gpu_gib
        ),
    ));
    Inspection {
        architecture,
        total_bytes,
        gpu_gib,
        checks,
    }
}

pub fn size_text(bytes: u64) -> String {
    let tenths = bytes.saturating_mul(10) / GIB;
    format!("{}.{} GB", tenths / 10, tenths % 10)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn file(path: &str, bytes: u64) -> ModelFile {
        ModelFile {
            path: path.to_owned(),
            bytes,
        }
    }

    fn limits() -> Limits {
        Limits {
            max_bytes: 60 * GIB,
            gpu_gib: 48,
        }
    }

    #[test]
    fn a_complete_llama_passes_every_check() {
        let files = [
            file("config.json", 600),
            file("tokenizer.json", 9_000),
            file("model-00001-of-00002.safetensors", 5 * GIB),
            file("model-00002-of-00002.safetensors", 3 * GIB),
        ];
        let config = br#"{"architectures": ["LlamaForCausalLM"]}"#;

        let inspection = inspect(&files, Some(config), &limits());

        assert!(inspection.passed(), "{:?}", inspection.checks);
        assert_eq!(inspection.architecture.as_deref(), Some("LlamaForCausalLM"));
        assert_eq!(inspection.gpu_gib, 12);
    }

    #[test]
    fn refuses_models_without_config_tokenizer_or_known_type() {
        let files = [file("model.safetensors", GIB)];

        let missing = inspect(&files, None, &limits());
        let unknown = inspect(
            &[file("config.json", 10), file("tokenizer.model", 10)],
            Some(br#"{"architectures": ["WhisperForConditionalGeneration"]}"#),
            &limits(),
        );
        let own_code = inspect(
            &files,
            Some(br#"{"architectures": ["LlamaForCausalLM"], "auto_map": {"AutoModel": "x.Y"}}"#),
            &limits(),
        );

        assert!(!missing.passed());
        assert!(missing.checks.iter().filter(|check| !check.ok).count() >= 3);
        assert!(!unknown.passed());
        assert!(!own_code.passed());
    }

    #[test]
    fn refuses_a_model_too_big_for_the_limit_or_the_gpu_share() {
        let files = [
            file("config.json", 10),
            file("tokenizer.json", 10),
            file("model.safetensors", 70 * GIB),
        ];

        let inspection = inspect(
            &files,
            Some(br#"{"architectures": ["Qwen2ForCausalLM"]}"#),
            &limits(),
        );

        assert!(!inspection.passed());
        assert!(inspection.gpu_gib > 48);
    }

    #[test]
    fn a_bert_embedding_model_passes_and_is_marked_as_an_embedding_model() {
        let files = [
            file("config.json", 600),
            file("vocab.txt", 200_000),
            file("tokenizer_config.json", 400),
            file("model.safetensors", 130_000_000),
        ];

        let inspection = inspect(
            &files,
            Some(br#"{"architectures": ["BertModel"]}"#),
            &limits(),
        );

        assert!(inspection.passed(), "{:?}", inspection.checks);
        assert!(is_embedding(inspection.architecture.as_deref()));
        assert!(!is_embedding(Some("LlamaForCausalLM")));
        assert!(!is_embedding(None));
    }

    #[test]
    fn downloads_only_the_files_vllm_reads() {
        let all = ["config.json", "model.safetensors", "pytorch_model.bin"];

        assert!(wanted("config.json", &all));
        assert!(wanted("model.safetensors", &all));
        assert!(!wanted("pytorch_model.bin", &all));
        assert!(wanted(
            "pytorch_model.bin",
            &["config.json", "pytorch_model.bin"]
        ));
        assert!(!wanted("original/consolidated.00.pth", &all));
        assert!(!wanted("model.gguf", &all));
        assert!(!wanted("modeling_custom.py", &all));
        assert!(wanted("LICENSE", &all));
    }
}
