use serde::Serialize;
use serde_json::Value;

const GIB: u64 = 1_073_741_824;
const LARGEST_CONFIG: u64 = 1_048_576;
const RUNNING_ROOM: u64 = 2 * GIB;
const SUPPORTED: [&str; 44] = [
    "LlamaForCausalLM",
    "MistralForCausalLM",
    "MixtralForCausalLM",
    "Qwen2ForCausalLM",
    "Qwen2MoeForCausalLM",
    "Qwen3ForCausalLM",
    "Qwen3MoeForCausalLM",
    "Qwen2VLForConditionalGeneration",
    "Qwen2_5_VLForConditionalGeneration",
    "GemmaForCausalLM",
    "Gemma2ForCausalLM",
    "Gemma3ForCausalLM",
    "Gemma3ForConditionalGeneration",
    "Phi3ForCausalLM",
    "PhiForCausalLM",
    "Phi3VForCausalLM",
    "DeepseekForCausalLM",
    "DeepseekV2ForCausalLM",
    "DeepseekV3ForCausalLM",
    "GPTNeoXForCausalLM",
    "GPT2LMHeadModel",
    "GPTBigCodeForCausalLM",
    "GPTJForCausalLM",
    "FalconForCausalLM",
    "Starcoder2ForCausalLM",
    "InternLM2ForCausalLM",
    "ChatGLMModel",
    "BaichuanForCausalLM",
    "CohereForCausalLM",
    "Cohere2ForCausalLM",
    "GraniteForCausalLM",
    "OlmoForCausalLM",
    "Olmo2ForCausalLM",
    "ExaoneForCausalLM",
    "MiniCPMForCausalLM",
    "GptOssForCausalLM",
    "LlavaForConditionalGeneration",
    "MllamaForConditionalGeneration",
    "BertModel",
    "RobertaModel",
    "XLMRobertaModel",
    "NomicBertModel",
    "ModernBertModel",
    "BertForSequenceClassification",
];
const EMBEDDING: [&str; 10] = [
    "BertModel",
    "RobertaModel",
    "XLMRobertaModel",
    "NomicBertModel",
    "ModernBertModel",
    "GteModel",
    "NewModel",
    "MistralModel",
    "Qwen2Model",
    "LlamaModel",
];
const EMBEDDING_FILES: [&str; 2] = ["modules.json", "sentence_bert_config.json"];
const TOKENIZER_FILES: [&str; 7] = [
    "tokenizer.json",
    "tokenizer.model",
    "tokenizer_config.json",
    "vocab.json",
    "vocab.txt",
    "spiece.model",
    "tiktoken.model",
];
const WEIGHT_ENDINGS: [&str; 3] = [".safetensors", ".bin", ".pt"];

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub(crate) struct ModelCheck {
    pub(crate) ready: bool,
    pub(crate) problems: Vec<String>,
    pub(crate) warnings: Vec<String>,
    pub(crate) architecture: Option<String>,
    pub(crate) embedding: bool,
    pub(crate) parameters: Option<u64>,
    pub(crate) dtype: Option<String>,
    pub(crate) size_bytes: u64,
    pub(crate) weights_bytes: u64,
    pub(crate) needs_gpu_bytes: u64,
}

pub(crate) struct Contents<'a> {
    pub(crate) config: Option<&'a Value>,
    pub(crate) files: Vec<&'a str>,
    pub(crate) size_bytes: u64,
}

pub(crate) fn largest_config() -> u64 {
    LARGEST_CONFIG
}

pub(crate) fn inspect(contents: &Contents<'_>) -> ModelCheck {
    let mut problems = Vec::new();
    let mut warnings = Vec::new();
    let names: Vec<&str> = contents
        .files
        .iter()
        .map(|path| path.rsplit('/').next().unwrap_or(path))
        .collect();
    let has = |wanted: &str| names.contains(&wanted);
    let Some(config) = contents.config else {
        problems.extend(file_problems(&names, false));
        return ModelCheck {
            ready: false,
            problems,
            warnings,
            architecture: None,
            embedding: false,
            parameters: None,
            dtype: None,
            size_bytes: contents.size_bytes,
            weights_bytes: contents.size_bytes,
            needs_gpu_bytes: needed(contents.size_bytes),
        };
    };
    let architecture = config["architectures"]
        .get(0)
        .and_then(Value::as_str)
        .map(str::to_owned);
    match architecture.as_deref() {
        None => problems.push(
            "config.json names no architecture, so the serving engine cannot tell how to run the model."
                .to_owned(),
        ),
        Some(name) if SUPPORTED.contains(&name) || EMBEDDING.contains(&name) => {}
        Some(name) if name.ends_with("ForCausalLM") => warnings.push(format!(
            "{name} is not on the list of architectures the studio has checked. The serving engine supports many more; if it fails to start, its log on Fix a problem says why."
        )),
        Some(name) => problems.push(format!(
            "The serving engine does not run {name} models. Pick a model with a supported architecture, such as Llama, Qwen, Mistral, Gemma or Phi."
        )),
    }
    problems.extend(file_problems(&names, true));
    let embedding = architecture
        .as_deref()
        .is_some_and(|name| EMBEDDING.contains(&name))
        || EMBEDDING_FILES.iter().any(|file| has(file));
    let text = text_config(config);
    let parameters = parameters(text);
    let dtype = dtype(config).map(str::to_owned);
    let bits = bits(config);
    let weights_bytes = parameters
        .map(|count| count.saturating_mul(bits) / 8)
        .filter(|bytes| *bytes > 0)
        .unwrap_or(contents.size_bytes);
    ModelCheck {
        ready: problems.is_empty(),
        problems,
        warnings,
        architecture,
        embedding,
        parameters,
        dtype,
        size_bytes: contents.size_bytes,
        weights_bytes,
        needs_gpu_bytes: needed(weights_bytes),
    }
}

pub(crate) fn file_problems(names: &[&str], config_read: bool) -> Vec<String> {
    let has = |wanted: &str| names.contains(&wanted);
    let mut problems = Vec::new();
    if !config_read {
        problems.push(
            "config.json is missing or could not be read. Every model needs it at the top of its folder; add the model's config.json and try again."
                .to_owned(),
        );
    }
    if !TOKENIZER_FILES.iter().any(|file| has(file)) {
        problems.push(
            "No tokenizer was found (tokenizer.json, tokenizer.model or tokenizer_config.json). Add the tokenizer files from the model's page."
                .to_owned(),
        );
    }
    if !names
        .iter()
        .any(|name| WEIGHT_ENDINGS.iter().any(|ending| name.ends_with(ending)))
    {
        problems.push(
            "No weight files were found (.safetensors or .bin). Add the model's weight files."
                .to_owned(),
        );
    }
    problems
}

pub(crate) fn fit_warning(
    check: &ModelCheck,
    folder: &str,
    gpu_bytes: u64,
    percent: u8,
    gpus: u64,
) -> Option<String> {
    let usable = gpu_bytes
        .saturating_mul(u64::from(percent))
        .saturating_div(100)
        .saturating_mul(gpus.max(1));
    (check.needs_gpu_bytes > usable).then(|| {
        format!(
            "{folder} will probably not fit: it needs about {} GB of GPU memory, and the engine may use about {} GB ({percent}% of {} GPU{} with {} GB each). Raise the GPU memory share, use a smaller or quantized model, or expect the engine to fail while loading.",
            gigabytes(check.needs_gpu_bytes),
            gigabytes(usable),
            gpus.max(1),
            if gpus > 1 { "s" } else { "" },
            gigabytes(gpu_bytes)
        )
    })
}

pub(crate) fn gigabytes(bytes: u64) -> u64 {
    bytes.saturating_add(GIB / 2) / GIB
}

fn needed(weights: u64) -> u64 {
    weights
        .saturating_mul(12)
        .saturating_div(10)
        .saturating_add(RUNNING_ROOM)
}

fn text_config(config: &Value) -> &Value {
    if config.get("hidden_size").is_some() {
        return config;
    }
    ["text_config", "llm_config", "language_config"]
        .iter()
        .find_map(|key| {
            config
                .get(*key)
                .filter(|inner| inner.get("hidden_size").is_some())
        })
        .unwrap_or(config)
}

fn number(config: &Value, keys: &[&str]) -> Option<u64> {
    keys.iter()
        .find_map(|key| config.get(*key).and_then(Value::as_u64))
}

fn parameters(config: &Value) -> Option<u64> {
    let hidden = number(config, &["hidden_size", "d_model", "n_embd"])?;
    let layers = number(config, &["num_hidden_layers", "n_layer", "num_layers"])?;
    let vocabulary = number(config, &["vocab_size"])?;
    let heads = number(config, &["num_attention_heads", "n_head"])
        .unwrap_or(1)
        .max(1);
    let shared = number(config, &["num_key_value_heads", "multi_query_group_num"]).unwrap_or(heads);
    let head_size = number(config, &["head_dim"]).unwrap_or(hidden / heads);
    let inner = number(config, &["intermediate_size", "ffn_dim", "n_inner"])
        .unwrap_or_else(|| hidden.saturating_mul(4));
    let attention = hidden
        .saturating_mul(heads.saturating_mul(head_size))
        .saturating_mul(2)
        .saturating_add(
            hidden
                .saturating_mul(shared.saturating_mul(head_size))
                .saturating_mul(2),
        );
    let experts = number(
        config,
        &["num_local_experts", "num_experts", "n_routed_experts"],
    )
    .unwrap_or(0);
    let feed_forward = if experts > 0 {
        let expert_inner = number(config, &["moe_intermediate_size"]).unwrap_or(inner);
        let shared_experts = number(config, &["n_shared_experts"]).unwrap_or(0);
        hidden
            .saturating_mul(expert_inner)
            .saturating_mul(3)
            .saturating_mul(experts.saturating_add(shared_experts))
    } else {
        hidden.saturating_mul(inner).saturating_mul(3)
    };
    let tied = config["tie_word_embeddings"].as_bool().unwrap_or(false);
    let embeddings = vocabulary
        .saturating_mul(hidden)
        .saturating_mul(if tied { 1 } else { 2 });
    Some(
        layers
            .saturating_mul(attention.saturating_add(feed_forward))
            .saturating_add(embeddings),
    )
}

fn dtype(config: &Value) -> Option<&str> {
    config["torch_dtype"]
        .as_str()
        .or_else(|| config["dtype"].as_str())
        .or_else(|| text_config(config)["torch_dtype"].as_str())
}

fn bits(config: &Value) -> u64 {
    let quantization = &config["quantization_config"];
    if let Some(bits) = quantization["bits"]
        .as_u64()
        .or_else(|| quantization["weight_bits"].as_u64())
    {
        return bits;
    }
    match quantization["quant_method"].as_str() {
        Some("fp8" | "compressed-tensors") => return 8,
        Some("mxfp4") => return 4,
        _ => {}
    }
    match dtype(config) {
        Some("float32") => 32,
        Some("float8_e4m3fn" | "int8") => 8,
        _ => 16,
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn qwen() -> Value {
        json!({
            "architectures": ["Qwen2ForCausalLM"],
            "hidden_size": 3584,
            "intermediate_size": 18944,
            "num_hidden_layers": 28,
            "num_attention_heads": 28,
            "num_key_value_heads": 4,
            "vocab_size": 152_064,
            "tie_word_embeddings": false,
            "torch_dtype": "bfloat16",
        })
    }

    #[test]
    fn estimates_a_seven_billion_model_at_about_fifteen_gigabytes() {
        let config = qwen();
        let check = inspect(&Contents {
            config: Some(&config),
            files: vec![
                "config.json",
                "tokenizer.json",
                "model-00001-of-00004.safetensors",
            ],
            size_bytes: 15_231_233_024,
        });

        assert!(check.ready, "{:?}", check.problems);
        assert!(!check.embedding);
        let billions = check.parameters.unwrap_or_default() / 1_000_000_000;
        assert_eq!(billions, 7);
        assert_eq!(gigabytes(check.weights_bytes), 14);
        assert_eq!(check.dtype.as_deref(), Some("bfloat16"));
    }

    #[test]
    fn names_each_missing_part() {
        let config = json!({ "architectures": ["WhisperForConditionalGeneration"] });
        let check = inspect(&Contents {
            config: Some(&config),
            files: vec!["config.json"],
            size_bytes: 10,
        });

        assert!(!check.ready);
        assert_eq!(check.problems.len(), 3);
        let missing = inspect(&Contents {
            config: None,
            files: vec![],
            size_bytes: 0,
        });
        assert!(
            missing
                .problems
                .iter()
                .any(|problem| problem.contains("config.json"))
        );
        assert_eq!(missing.problems.len(), 3);
    }

    #[test]
    fn marks_sentence_transformer_folders_and_bert_models_as_embeddings() {
        let bert = json!({ "architectures": ["BertModel"], "hidden_size": 384, "num_hidden_layers": 12, "vocab_size": 30522 });
        let check = inspect(&Contents {
            config: Some(&bert),
            files: vec!["config.json", "vocab.txt", "model.safetensors"],
            size_bytes: 90_000_000,
        });
        assert!(check.embedding);
        let qwen = qwen();
        let check = inspect(&Contents {
            config: Some(&qwen),
            files: vec![
                "config.json",
                "tokenizer.json",
                "model.safetensors",
                "modules.json",
            ],
            size_bytes: 1,
        });
        assert!(check.embedding);
    }

    #[test]
    fn warns_when_a_model_needs_more_than_the_engine_may_use() {
        let config = json!({
            "architectures": ["LlamaForCausalLM"],
            "hidden_size": 8192,
            "intermediate_size": 28672,
            "num_hidden_layers": 80,
            "num_attention_heads": 64,
            "num_key_value_heads": 8,
            "vocab_size": 128_256,
            "torch_dtype": "bfloat16",
        });
        let check = inspect(&Contents {
            config: Some(&config),
            files: vec!["config.json", "tokenizer.json", "model.safetensors"],
            size_bytes: 1,
        });
        let gpu = 96 * GIB;

        assert!(fit_warning(&check, "llama-70b", gpu, 90, 1).is_some());
        assert!(fit_warning(&check, "llama-70b", gpu, 90, 2).is_none());
        let small = inspect(&Contents {
            config: Some(&qwen()),
            files: vec!["config.json", "tokenizer.json", "model.safetensors"],
            size_bytes: 1,
        });
        assert!(fit_warning(&small, "qwen", gpu, 90, 1).is_none());
    }

    #[test]
    fn a_four_bit_model_needs_a_quarter_of_the_memory() {
        let mut config = qwen();
        config["quantization_config"] = json!({ "quant_method": "awq", "bits": 4 });
        let check = inspect(&Contents {
            config: Some(&config),
            files: vec!["config.json", "tokenizer.json", "model.safetensors"],
            size_bytes: 1,
        });

        assert_eq!(gigabytes(check.weights_bytes), 4);
    }
}
