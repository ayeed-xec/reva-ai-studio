use std::sync::{Arc, PoisonError, RwLock};
use std::time::Duration;

use prometheus::IntCounter;
use serde_json::{Value, json};
use studio_ports::inference::Tier;
use studio_ports::traces::{ModelTrace, ModelTraces};
use studio_ports::value::SecretText;
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::sync::mpsc;
use tokio::time::Instant;
use url::Url;

const QUEUE: usize = 2048;
const BATCH: usize = 100;
const FLUSH_EVERY: Duration = Duration::from_secs(2);
const SEND_LIMIT: Duration = Duration::from_secs(10);
const OTLP_PATH: &str = "api/public/otel/v1/traces";

#[derive(Clone, Debug)]
pub struct LangfuseSettings {
    pub enabled: bool,
    pub host: Url,
    pub public_key: String,
    pub secret_key: SecretText,
    pub sample_rate: f64,
    pub capture_content: bool,
}

type Shared = Arc<RwLock<Option<Arc<LangfuseSettings>>>>;

pub struct Langfuse {
    settings: Shared,
    queue: mpsc::Sender<ModelTrace>,
    dropped: IntCounter,
}

impl Langfuse {
    pub fn start(
        http: reqwest::Client,
        settings: Option<LangfuseSettings>,
        dropped: IntCounter,
    ) -> Arc<Self> {
        let (queue, waiting) = mpsc::channel(QUEUE);
        let settings: Shared = Arc::new(RwLock::new(settings.map(Arc::new)));
        tokio::spawn(ship(http, Arc::clone(&settings), waiting, dropped.clone()));
        Arc::new(Self {
            settings,
            queue,
            dropped,
        })
    }

    pub fn reconfigure(&self, settings: Option<LangfuseSettings>) {
        *self
            .settings
            .write()
            .unwrap_or_else(PoisonError::into_inner) = settings.map(Arc::new);
    }

    pub fn dropped(&self) -> u64 {
        self.dropped.get()
    }

    pub fn settings(&self) -> Option<LangfuseSettings> {
        current(&self.settings).map(|settings| (*settings).clone())
    }

    fn active(&self) -> Option<Arc<LangfuseSettings>> {
        current(&self.settings).filter(|settings| settings.enabled && settings.sample_rate > 0.0)
    }
}

fn current(settings: &Shared) -> Option<Arc<LangfuseSettings>> {
    settings
        .read()
        .unwrap_or_else(PoisonError::into_inner)
        .clone()
}

impl ModelTraces for Langfuse {
    fn enabled(&self) -> bool {
        self.active().is_some()
    }

    fn captures_content(&self) -> bool {
        self.active()
            .is_some_and(|settings| settings.capture_content)
    }

    fn record(&self, mut trace: ModelTrace) {
        let Some(settings) = self.active() else {
            return;
        };
        if !sampled(&trace, settings.sample_rate) {
            return;
        }
        if !settings.capture_content {
            trace.prompt = None;
            trace.completion = None;
        }
        if self.queue.try_send(trace).is_err() {
            self.dropped.inc();
        }
    }
}

fn sampled(trace: &ModelTrace, rate: f64) -> bool {
    let draw =
        f64::from(u32::try_from(trace.id.as_u64_pair().1 >> 32).unwrap_or(0)) / f64::from(u32::MAX);
    rate >= 1.0 || draw < rate
}

async fn ship(
    http: reqwest::Client,
    settings: Shared,
    mut waiting: mpsc::Receiver<ModelTrace>,
    dropped: IntCounter,
) {
    while let Some(first) = waiting.recv().await {
        let mut batch = vec![first];
        let due = Instant::now() + FLUSH_EVERY;
        while batch.len() < BATCH {
            match tokio::time::timeout_at(due, waiting.recv()).await {
                Ok(Some(trace)) => batch.push(trace),
                Ok(None) | Err(_) => break,
            }
        }
        let Some(settings) = current(&settings).filter(|settings| settings.enabled) else {
            continue;
        };
        if let Err(error) = send(&http, &settings, &batch).await {
            dropped.inc_by(batch.len() as u64);
            tracing::warn!(%error, traces = batch.len(), "model-call traces could not be sent to Langfuse and were dropped");
        }
    }
}

async fn send(
    http: &reqwest::Client,
    settings: &LangfuseSettings,
    batch: &[ModelTrace],
) -> Result<(), String> {
    let url = format!(
        "{}/{OTLP_PATH}",
        settings.host.as_str().trim_end_matches('/')
    );
    let response = http
        .post(url)
        .basic_auth(&settings.public_key, Some(settings.secret_key.expose()))
        .header("x-langfuse-ingestion-version", "4")
        .timeout(SEND_LIMIT)
        .json(&otlp(batch))
        .send()
        .await
        .map_err(|error| error.to_string())?;
    let status = response.status();
    if status.is_success() {
        Ok(())
    } else {
        Err(format!("Langfuse answered HTTP {status}"))
    }
}

pub fn otlp(batch: &[ModelTrace]) -> Value {
    let spans: Vec<Value> = batch.iter().flat_map(spans).collect();
    json!({
        "resourceSpans": [{
            "resource": { "attributes": [text("service.name", "reva-ai-studio")] },
            "scopeSpans": [{ "scope": { "name": "reva-ai-studio" }, "spans": spans }],
        }],
    })
}

fn spans(trace: &ModelTrace) -> [Value; 2] {
    let trace_id = trace.id.simple().to_string();
    let (high, low) = trace.id.as_u64_pair();
    let root_id = format!("{low:016x}");
    let call_id = format!("{high:016x}");
    let start = nanos(trace.at);
    let end = nanos(trace.at + trace.duration);
    let status = if trace.outcome == "failed" {
        json!({ "code": 2, "message": trace.error.clone().unwrap_or_default() })
    } else {
        json!({ "code": 1 })
    };
    [
        json!({
            "traceId": trace_id,
            "spanId": root_id,
            "name": trace.source,
            "kind": 1,
            "startTimeUnixNano": start,
            "endTimeUnixNano": end,
            "attributes": trace_attributes(trace),
            "status": status,
        }),
        json!({
            "traceId": trace_id,
            "spanId": call_id,
            "parentSpanId": root_id,
            "name": trace.kind,
            "kind": 3,
            "startTimeUnixNano": start,
            "endTimeUnixNano": end,
            "attributes": call_attributes(trace),
            "status": status,
        }),
    ]
}

fn trace_attributes(trace: &ModelTrace) -> Vec<Value> {
    let tier = trace.tier.map(tier_name);
    let mut tags = vec![trace.source.clone()];
    tags.extend(tier.map(str::to_owned));
    let mut root = vec![
        text("langfuse.trace.name", &trace.source),
        text("langfuse.user.id", trace.user.to_string()),
        list("langfuse.trace.tags", &tags),
        text("langfuse.trace.metadata.source", &trace.source),
        text("langfuse.trace.metadata.outcome", &trace.outcome),
        int(
            "langfuse.trace.metadata.attachment_count",
            trace.attachments.len() as u64,
        ),
        list(
            "langfuse.trace.metadata.attachment_types",
            &trace.attachments,
        ),
        int(
            "langfuse.trace.metadata.queue_wait_ms",
            millis(trace.queue_wait),
        ),
    ];
    root.extend(tier.map(|tier| text("langfuse.trace.metadata.tier", tier)));
    root.extend(
        trace
            .role
            .as_ref()
            .map(|role| text("langfuse.trace.metadata.role", role)),
    );
    root.extend(
        trace
            .cohort
            .as_ref()
            .map(|cohort| text("langfuse.trace.metadata.cohort", cohort)),
    );
    root
}

fn call_attributes(trace: &ModelTrace) -> Vec<Value> {
    let tier = trace.tier.map(tier_name);
    let mut call = vec![
        text(
            "langfuse.observation.type",
            if trace.kind == "embedding" {
                "embedding"
            } else {
                "generation"
            },
        ),
        text("langfuse.observation.model.name", &trace.model),
        text(
            "langfuse.observation.usage_details",
            json!({
                "input": trace.prompt_tokens,
                "output": trace.completion_tokens,
                "total": trace.prompt_tokens.saturating_add(trace.completion_tokens),
            })
            .to_string(),
        ),
        text("langfuse.observation.level", level(&trace.outcome)),
        int(
            "langfuse.observation.metadata.latency_ms",
            millis(trace.duration),
        ),
    ];
    call.extend(tier.map(|tier| text("langfuse.observation.metadata.tier", tier)));
    if let Some(first) = trace.first_token {
        call.push(int(
            "langfuse.observation.metadata.time_to_first_token_ms",
            millis(first),
        ));
        if let Ok(at) = (trace.at + first).format(&Rfc3339) {
            call.push(text("langfuse.observation.completion_start_time", at));
        }
    }
    call.extend(
        trace
            .error
            .as_ref()
            .map(|error| text("langfuse.observation.status_message", error)),
    );
    call.extend(
        trace
            .prompt
            .as_ref()
            .map(|prompt| text("langfuse.observation.input", prompt)),
    );
    call.extend(
        trace
            .completion
            .as_ref()
            .map(|completion| text("langfuse.observation.output", completion)),
    );
    call
}

fn level(outcome: &str) -> &'static str {
    match outcome {
        "completed" => "DEFAULT",
        "failed" => "ERROR",
        _ => "WARNING",
    }
}

fn tier_name(tier: Tier) -> &'static str {
    match tier {
        Tier::Student => "student",
        Tier::Researcher => "researcher",
    }
}

fn nanos(at: OffsetDateTime) -> String {
    at.unix_timestamp_nanos().to_string()
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

fn text(key: &str, value: impl AsRef<str>) -> Value {
    json!({ "key": key, "value": { "stringValue": value.as_ref() } })
}

fn int(key: &str, value: u64) -> Value {
    json!({ "key": key, "value": { "intValue": value.to_string() } })
}

fn list(key: &str, values: &[String]) -> Value {
    let values: Vec<Value> = values
        .iter()
        .map(|value| json!({ "stringValue": value }))
        .collect();
    json!({ "key": key, "value": { "arrayValue": { "values": values } } })
}
