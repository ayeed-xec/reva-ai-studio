use std::ops::RangeInclusive;

use serde::Serialize;
use serde_json::{Map, Value, json};
use studio_cluster::kubernetes::patches::merge;
use studio_cluster::kubernetes::{Kind, ObjectRef};

use super::{ChangeKind, ChangeSeed, people};
use crate::actions::{Draft, EngineModel, Refusal, Target, Work};
use crate::config::Console;
use crate::error::ConsoleFailure;

pub(crate) const TOOL_PARSERS: [&str; 3] = ["hermes", "llama3_json", "mistral"];
const SERVED_NAME: &str = "--served-model-name";
const GPU_MEMORY_PERCENT: RangeInclusive<u8> = 10..=95;
const LONGEST_REQUEST: RangeInclusive<u32> = 256..=1_048_576;
const LONGEST_TEMPLATE: usize = 65_536;
const LONGEST_NAME: usize = 200;
const LONGEST_LABEL: usize = 63;

#[derive(Debug, Serialize)]
pub(crate) struct EngineView {
    pub(crate) name: String,
    model_url: Option<String>,
    served_name: Option<String>,
    running: bool,
    ready: u32,
    tool_parser: Option<String>,
    gpu_memory_percent: Option<u8>,
    longest_request: Option<u64>,
}

pub(crate) fn view(runtime: &Value, ready: u32) -> EngineView {
    let model = &runtime["spec"]["model"];
    EngineView {
        name: name(runtime).to_owned(),
        model_url: model["modelURL"].as_str().map(str::to_owned),
        served_name: served_name(runtime).map(str::to_owned),
        running: replicas(runtime) > 0,
        ready,
        tool_parser: model["enableTool"]
            .as_bool()
            .unwrap_or(false)
            .then(|| model["toolCallParser"].as_str().map(str::to_owned))
            .flatten(),
        gpu_memory_percent: gpu_memory_percent(
            &runtime["spec"]["vllmConfig"]["gpuMemoryUtilization"],
        ),
        longest_request: model["maxModelLen"].as_u64(),
    }
}

pub(crate) fn name(runtime: &Value) -> &str {
    runtime["metadata"]["name"].as_str().unwrap_or_default()
}

pub(crate) fn replicas(runtime: &Value) -> u64 {
    runtime["spec"]["deploymentConfig"]["replicas"]
        .as_u64()
        .unwrap_or(1)
}

pub(crate) fn served_name(runtime: &Value) -> Option<&str> {
    let arguments = runtime["spec"]["vllmConfig"]["extraArgs"].as_array()?;
    arguments.iter().enumerate().find_map(|(at, argument)| {
        let argument = argument.as_str()?;
        if argument == SERVED_NAME {
            arguments.get(at.checked_add(1)?)?.as_str()
        } else {
            argument.strip_prefix(SERVED_NAME)?.strip_prefix('=')
        }
    })
}

pub(crate) fn tier_of<'a>(runtime: &'a Value, label: &str) -> Option<&'a str> {
    match runtime {
        Value::Object(fields) => {
            if let Some(tier) = fields.get(label).and_then(Value::as_str) {
                return Some(tier);
            }
            if fields.get("key").and_then(Value::as_str) == Some(label) {
                if let Some(tier) = fields["values"].get(0).and_then(Value::as_str) {
                    return Some(tier);
                }
            }
            fields.values().find_map(|value| tier_of(value, label))
        }
        Value::Array(items) => items.iter().find_map(|value| tier_of(value, label)),
        _ => None,
    }
}

pub(crate) fn tier(console: &Console, runtime: &Value) -> Result<String, Refusal> {
    tier_of(&runtime["spec"], &console.pool_label)
        .filter(|tier| console.serving.tiers.iter().any(|known| known == tier))
        .map(str::to_owned)
        .ok_or_else(|| {
            Refusal::NotAllowed(format!(
                "{} is not pinned to a serving tier's server, so the console cannot tell whose chat it affects. Fix its server label in its file first.",
                name(runtime)
            ))
        })
}

pub(crate) fn state(runtime: &Value) -> Value {
    let spec = &runtime["spec"];
    json!({
        "metadata": { "labels": { "model": runtime["metadata"]["labels"]["model"] } },
        "spec": {
            "model": spec["model"],
            "vllmConfig": {
                "gpuMemoryUtilization": spec["vllmConfig"]["gpuMemoryUtilization"],
                "extraArgs": spec["vllmConfig"]["extraArgs"],
            },
            "deploymentConfig": { "replicas": spec["deploymentConfig"]["replicas"] },
        },
    })
}

pub(crate) fn inverse(current: &Value, patch: &Value) -> Value {
    match patch {
        Value::Object(fields) => Value::Object(
            fields
                .iter()
                .map(|(key, change)| {
                    let now = current.get(key).unwrap_or(&Value::Null);
                    let undo = if change.is_object() && now.is_object() {
                        inverse(now, change)
                    } else {
                        now.clone()
                    };
                    (key.clone(), undo)
                })
                .collect::<Map<String, Value>>(),
        ),
        _ => current.clone(),
    }
}

pub(crate) fn check(model: &EngineModel) -> Result<(), Refusal> {
    let refuse = |text: &str| Err(Refusal::NotAllowed(text.to_owned()));
    if !is_word(&model.served_name) {
        return refuse(
            "Give the model a name people will see, without spaces, such as qwen2.5-7b-instruct.",
        );
    }
    if !is_word(&model.model_url) {
        return refuse(
            "Name the model folder or the Hugging Face model, without spaces, such as /data/models/qwen2.5-7b-instruct.",
        );
    }
    if model
        .gpu_memory_percent
        .is_some_and(|percent| !GPU_MEMORY_PERCENT.contains(&percent))
    {
        return refuse("The GPU memory share must be between 10 and 95 percent.");
    }
    if model
        .longest_request
        .is_some_and(|words| !LONGEST_REQUEST.contains(&words))
    {
        return refuse("The longest request must be between 256 and 1048576 tokens.");
    }
    check_tools(model.tool_parser.as_deref(), model.chat_template.as_deref())
}

fn check_tools(parser: Option<&str>, template: Option<&str>) -> Result<(), Refusal> {
    if parser.is_some_and(|parser| !TOOL_PARSERS.contains(&parser)) {
        return Err(Refusal::NotAllowed(format!(
            "Tool calling understands these formats: {}.",
            TOOL_PARSERS.join(", ")
        )));
    }
    if template.is_some_and(|template| template.len() > LONGEST_TEMPLATE) {
        return Err(Refusal::NotAllowed(
            "The chat template is longer than 64 KB. Use the model's own template or a shorter one."
                .to_owned(),
        ));
    }
    Ok(())
}

fn is_word(text: &str) -> bool {
    !text.is_empty() && text.len() <= LONGEST_NAME && !text.chars().any(char::is_whitespace)
}

pub(crate) fn model_patch(runtime: &Value, model: &EngineModel) -> Value {
    let mut settings = tool_settings(model.tool_parser.as_deref(), model.chat_template.as_deref());
    settings["modelURL"] = json!(model.model_url);
    settings["maxModelLen"] = json!(model.longest_request);
    json!({
        "metadata": { "labels": { "model": label(&model.served_name) } },
        "spec": {
            "model": settings,
            "vllmConfig": {
                "gpuMemoryUtilization": model.gpu_memory_percent.map(share),
                "extraArgs": with_served_name(runtime, &model.served_name),
            },
            "deploymentConfig": { "replicas": replicas(runtime).max(1) },
        },
    })
}

fn tool_settings(parser: Option<&str>, template: Option<&str>) -> Value {
    json!({
        "enableTool": parser.is_some(),
        "toolCallParser": parser,
        "chatTemplate": parser.and(template),
    })
}

fn share(percent: u8) -> String {
    format!("0.{percent:02}")
}

fn gpu_memory_percent(value: &Value) -> Option<u8> {
    let share: f64 = match value {
        Value::String(text) => text.parse().ok()?,
        Value::Number(number) => number.as_f64()?,
        _ => return None,
    };
    format!("{:.0}", share * 100.0).parse().ok()
}

fn with_served_name(runtime: &Value, served: &str) -> Vec<String> {
    let arguments: Vec<String> = runtime["spec"]["vllmConfig"]["extraArgs"]
        .as_array()
        .map(|arguments| {
            arguments
                .iter()
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default();
    let mut kept = Vec::with_capacity(arguments.len().saturating_add(2));
    let mut skip_value = false;
    for argument in arguments {
        if skip_value {
            skip_value = false;
        } else if argument == SERVED_NAME {
            skip_value = true;
        } else if !argument.starts_with(&format!("{SERVED_NAME}=")) {
            kept.push(argument);
        }
    }
    kept.push(SERVED_NAME.to_owned());
    kept.push(served.to_owned());
    kept
}

fn label(served: &str) -> String {
    let cleaned: String = served
        .chars()
        .map(|letter| {
            if letter.is_ascii_alphanumeric() || "-_.".contains(letter) {
                letter
            } else {
                '-'
            }
        })
        .take(LONGEST_LABEL)
        .collect();
    cleaned
        .trim_matches(|letter: char| !letter.is_ascii_alphanumeric())
        .to_owned()
}

pub(crate) fn runtime_target(console: &Console, engine: &str) -> Target {
    Target {
        kind: Some(Kind::VLLM_RUNTIMES),
        namespace: Some(console.serving.namespace.clone()),
        name: engine.to_owned(),
    }
}

pub(crate) async fn runtime(console: &Console, engine: &str) -> Result<Value, ConsoleFailure> {
    find(console, engine).await?.ok_or_else(|| {
        ConsoleFailure::Missing(format!(
            "There is no engine named {engine}. Reload the Model serving page."
        ))
    })
}

pub(crate) async fn find(console: &Console, engine: &str) -> Result<Option<Value>, ConsoleFailure> {
    Ok(console
        .cluster
        .get(ObjectRef {
            kind: Kind::VLLM_RUNTIMES,
            namespace: Some(&console.serving.namespace),
            name: engine,
        })
        .await?)
}

pub(crate) async fn scale(
    console: &Console,
    engine: &str,
    running: bool,
) -> Result<Draft, ConsoleFailure> {
    let summary = if running {
        format!("Start {engine}")
    } else {
        format!("Stop {engine}")
    };
    let patch = json!({ "spec": { "deploymentConfig": { "replicas": u8::from(running) } } });
    settings(console, engine, patch, summary).await
}

pub(crate) async fn tune(
    console: &Console,
    engine: &str,
    gpu_memory_percent: Option<u8>,
    longest_request: Option<u32>,
) -> Result<Draft, ConsoleFailure> {
    if gpu_memory_percent.is_none() && longest_request.is_none() {
        return Err(Refusal::NothingToChange(
            "Give a new GPU memory share, a new longest request, or both.".to_owned(),
        )
        .into());
    }
    let mut patch = json!({ "spec": {} });
    if let Some(percent) = gpu_memory_percent {
        if !GPU_MEMORY_PERCENT.contains(&percent) {
            return Err(Refusal::NotAllowed(
                "The GPU memory share must be between 10 and 95 percent.".to_owned(),
            )
            .into());
        }
        patch["spec"]["vllmConfig"] = json!({ "gpuMemoryUtilization": share(percent) });
    }
    if let Some(words) = longest_request {
        if !LONGEST_REQUEST.contains(&words) {
            return Err(Refusal::NotAllowed(
                "The longest request must be between 256 and 1048576 tokens.".to_owned(),
            )
            .into());
        }
        patch["spec"]["model"] = json!({ "maxModelLen": words });
    }
    settings(
        console,
        engine,
        patch,
        format!("Change the GPU memory and request size of {engine}"),
    )
    .await
}

pub(crate) async fn tools(
    console: &Console,
    engine: &str,
    parser: Option<&str>,
    template: Option<&str>,
) -> Result<Draft, ConsoleFailure> {
    check_tools(parser, template)?;
    let summary = match parser {
        Some(parser) => format!("Turn on tool calling ({parser}) for {engine}"),
        None => format!("Turn off tool calling for {engine}"),
    };
    let patch = json!({ "spec": { "model": tool_settings(parser, template) } });
    settings(console, engine, patch, summary).await
}

async fn settings(
    console: &Console,
    engine: &str,
    patch: Value,
    summary: String,
) -> Result<Draft, ConsoleFailure> {
    let runtime = runtime(console, engine).await?;
    let tier = tier(console, &runtime)?;
    let before = state(&runtime);
    let mut after = before.clone();
    merge(&mut after, &patch);
    if after == before {
        return Err(
            Refusal::NothingToChange(format!("{engine} already has these settings.")).into(),
        );
    }
    let served = served_name(&runtime).unwrap_or(engine);
    let stopping = patch["spec"]["deploymentConfig"]["replicas"] == json!(0);
    Ok(Draft {
        impact: vec![
            if stopping {
                format!(
                    "{} cannot use {served} until you start {engine} again.",
                    people(&tier)
                )
            } else {
                format!(
                    "{} cannot use {served} for about 2-10 minutes while {engine} restarts.",
                    people(&tier)
                )
            },
            format!("Then the router {tier}-router restarts so it finds the engine again."),
            "The steps run one after another on the Model serving page, where you can follow them."
                .to_owned(),
        ],
        summary,
        before,
        target: runtime_target(console, engine),
        work: Work::Begin(ChangeSeed {
            kind: ChangeKind::ChangeSettings,
            tier,
            engine: engine.to_owned(),
            previous: inverse(&runtime, &patch),
            wanted: patch.clone(),
        }),
        patch,
        evict: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine() -> Value {
        json!({
            "metadata": { "name": "student-llm", "labels": { "model": "qwen" } },
            "spec": {
                "model": { "modelURL": "/data/models/qwen", "enableTool": true, "toolCallParser": "hermes" },
                "vllmConfig": {
                    "gpuMemoryUtilization": "0.85",
                    "extraArgs": ["--disable-log-requests", "--served-model-name", "qwen"],
                },
                "deploymentConfig": {
                    "replicas": 1,
                    "nodeSelectorTerms": [{ "matchExpressions": [
                        { "key": "reva.miphi.ai/workload", "operator": "In", "values": ["student"] },
                    ] }],
                },
            },
        })
    }

    fn llama() -> EngineModel {
        EngineModel {
            engine: "student-llm".to_owned(),
            model_url: "/data/models/llama-3.1-8b".to_owned(),
            served_name: "meta/llama-3.1-8b".to_owned(),
            gpu_memory_percent: Some(80),
            longest_request: None,
            tool_parser: None,
            chat_template: Some("ignored without a parser".to_owned()),
        }
    }

    #[test]
    fn reads_the_served_name_the_tier_and_the_gpu_share() {
        let runtime = engine();

        assert_eq!(served_name(&runtime), Some("qwen"));
        assert_eq!(
            tier_of(&runtime["spec"], "reva.miphi.ai/workload"),
            Some("student")
        );
        assert_eq!(
            gpu_memory_percent(&runtime["spec"]["vllmConfig"]["gpuMemoryUtilization"]),
            Some(85)
        );
        assert_eq!(
            served_name(
                &json!({ "spec": { "vllmConfig": { "extraArgs": ["--served-model-name=phi"] } } })
            ),
            Some("phi")
        );
    }

    #[test]
    fn a_model_patch_replaces_the_served_name_and_clears_tool_calling() {
        let patch = model_patch(&engine(), &llama());

        assert_eq!(
            patch["spec"]["vllmConfig"]["extraArgs"],
            json!([
                "--disable-log-requests",
                "--served-model-name",
                "meta/llama-3.1-8b"
            ])
        );
        assert_eq!(patch["metadata"]["labels"]["model"], "meta-llama-3.1-8b");
        assert_eq!(patch["spec"]["vllmConfig"]["gpuMemoryUtilization"], "0.80");
        assert_eq!(patch["spec"]["model"]["enableTool"], false);
        assert_eq!(patch["spec"]["model"]["toolCallParser"], Value::Null);
        assert_eq!(patch["spec"]["model"]["chatTemplate"], Value::Null);
        assert_eq!(patch["spec"]["deploymentConfig"]["replicas"], 1);
    }

    #[test]
    fn the_inverse_of_a_patch_puts_back_every_value_it_touches() {
        let runtime = engine();
        let patch = model_patch(&runtime, &llama());
        let mut changed = runtime.clone();
        merge(&mut changed, &patch);

        merge(&mut changed, &inverse(&runtime, &patch));

        assert_eq!(changed, runtime);
    }

    #[test]
    fn refuses_unknown_tool_formats_and_out_of_range_settings() {
        let mut model = llama();
        model.tool_parser = Some("xml".to_owned());
        assert!(matches!(check(&model), Err(Refusal::NotAllowed(_))));
        model.tool_parser = None;
        model.gpu_memory_percent = Some(99);
        assert!(matches!(check(&model), Err(Refusal::NotAllowed(_))));
        model.gpu_memory_percent = Some(90);
        model.served_name = "two words".to_owned();
        assert!(matches!(check(&model), Err(Refusal::NotAllowed(_))));
    }
}
