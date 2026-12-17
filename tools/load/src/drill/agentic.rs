use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use reqwest::header::HeaderValue;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tokio::task::JoinSet;
use url::Url;

use super::{DrillError, DrillReport, Record, Tally, arrival, percentile};
use crate::scenario::{Percent, Seconds};

mod turn;

use turn::{Answer, Endpoint, Failure};

const SYSTEM: &str = "You are a coding agent working in a large repository. Work in small steps. In every step call exactly one tool, read its result, then decide the next step. Only answer in plain text when you report progress.";
const FOLLOW_UP: &str = "Go on with the next step. Use a tool.";
const CHARACTERS_PER_TOKEN: usize = 4;
const WORDS_PER_LINE: u32 = 16;
const WORDS: [&str; 48] = [
    "the", "build", "test", "error", "file", "line", "module", "value", "queue", "worker", "start",
    "stop", "read", "write", "open", "close", "check", "pass", "fail", "retry", "cache", "index",
    "table", "row", "user", "group", "token", "limit", "time", "wait", "send", "take", "node",
    "disk", "memory", "thread", "lock", "path", "name", "type", "list", "map", "set", "key", "log",
    "trace", "debug", "warn",
];

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AgenticRamp {
    pub base_url: Url,
    pub model: String,
    pub report: Option<PathBuf>,
    #[serde(default = "default_steps")]
    pub steps: Vec<u32>,
    #[serde(default = "default_step_seconds")]
    pub step_seconds: Seconds,
    #[serde(default = "default_ramp_seconds")]
    pub ramp_seconds: Seconds,
    #[serde(default = "default_turns")]
    pub turns: u32,
    #[serde(default = "default_tool_result_tokens")]
    pub tool_result_tokens: u32,
    #[serde(default = "default_max_context_tokens")]
    pub max_context_tokens: u64,
    #[serde(default = "default_max_output_tokens")]
    pub max_output_tokens: u32,
    #[serde(default)]
    pub enable_thinking: bool,
    #[serde(default = "default_request_timeout_seconds")]
    pub request_timeout_seconds: Seconds,
    #[serde(default = "default_failure_pause_seconds")]
    pub failure_pause_seconds: Seconds,
    #[serde(default = "default_min_success_percent")]
    pub min_success_percent: Percent,
    #[serde(default = "default_max_first_token_p95_seconds")]
    pub max_first_token_p95_seconds: Seconds,
}

fn default_steps() -> Vec<u32> {
    vec![25, 50, 100, 200, 400]
}

fn default_step_seconds() -> Seconds {
    Duration::from_secs(300).into()
}

fn default_ramp_seconds() -> Seconds {
    Duration::from_secs(10).into()
}

fn default_turns() -> u32 {
    20
}

fn default_tool_result_tokens() -> u32 {
    1_500
}

fn default_max_context_tokens() -> u64 {
    60_000
}

fn default_max_output_tokens() -> u32 {
    400
}

fn default_request_timeout_seconds() -> Seconds {
    Duration::from_secs(300).into()
}

fn default_failure_pause_seconds() -> Seconds {
    Duration::from_secs(1).into()
}

fn default_min_success_percent() -> Percent {
    Percent(90)
}

fn default_max_first_token_p95_seconds() -> Seconds {
    Duration::from_secs(30).into()
}

impl AgenticRamp {
    fn check(&self) -> Result<(), DrillError> {
        let rising = self.steps.windows(2).all(|pair| pair[0] < pair[1]);
        if self.steps.first().is_none_or(|first| *first == 0) || !rising {
            return Err(DrillError::Setup(
                "steps must be a rising list of concurrency levels, each above zero".to_owned(),
            ));
        }
        if self.turns == 0 {
            return Err(DrillError::Setup("turns must be above zero".to_owned()));
        }
        Ok(())
    }
}

pub struct Bearer(HeaderValue);

impl Bearer {
    pub fn read(path: &Path) -> Result<Self, DrillError> {
        let text = std::fs::read_to_string(path).map_err(|source| {
            DrillError::Setup(format!(
                "could not read the token file {}: {source}",
                path.display()
            ))
        })?;
        Self::parse(&text)
    }

    pub fn parse(text: &str) -> Result<Self, DrillError> {
        let token = text.trim();
        if token.is_empty() {
            return Err(DrillError::Setup("the token file is empty".to_owned()));
        }
        let mut value = HeaderValue::from_str(&format!("Bearer {token}")).map_err(|_| {
            DrillError::Setup("the token file does not hold one usable token".to_owned())
        })?;
        value.set_sensitive(true);
        Ok(Self(value))
    }
}

#[derive(Serialize)]
struct Request<'a> {
    model: &'a str,
    messages: &'a [Value],
    tools: &'a Value,
    stream: bool,
    stream_options: StreamOptions,
    max_tokens: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    chat_template_kwargs: Option<TemplateArguments>,
}

#[derive(Serialize)]
struct StreamOptions {
    include_usage: bool,
}

#[derive(Serialize)]
struct TemplateArguments {
    enable_thinking: bool,
}

struct Shared {
    endpoint: Endpoint,
    drill: AgenticRamp,
    tools: Value,
    sessions: AtomicU64,
    events: Mutex<Vec<Event>>,
}

enum Event {
    Started,
    Finished,
    Failed,
    Answered(Sample),
    Refused(Failure),
}

struct Sample {
    first_token: Duration,
    total: Duration,
    prompt_tokens: u64,
    output_tokens: u64,
    tool_call: bool,
    estimated: bool,
}

impl Shared {
    fn log(&self, event: Event) {
        self.events
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(event);
    }

    fn take(&self) -> Vec<Event> {
        std::mem::take(&mut *self.events.lock().unwrap_or_else(PoisonError::into_inner))
    }

    fn request<'a>(&'a self, messages: &'a [Value]) -> Request<'a> {
        Request {
            model: &self.drill.model,
            messages,
            tools: &self.tools,
            stream: true,
            stream_options: StreamOptions {
                include_usage: true,
            },
            max_tokens: self.drill.max_output_tokens,
            chat_template_kwargs: (!self.drill.enable_thinking).then_some(TemplateArguments {
                enable_thinking: false,
            }),
        }
    }
}

struct Words(u64);

impl Words {
    fn word(&mut self) -> &'static str {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let pick = usize::try_from(self.0 >> 40).unwrap_or(0) % WORDS.len();
        WORDS[pick]
    }

    fn text(&mut self, words: u32) -> String {
        let mut text = String::new();
        for position in 0..words {
            if position > 0 {
                text.push(if position % WORDS_PER_LINE == 0 {
                    '\n'
                } else {
                    ' '
                });
            }
            text.push_str(self.word());
        }
        text
    }
}

fn tools() -> Value {
    let tool = |name: &str, description: &str, argument: &str| {
        json!({
            "type": "function",
            "function": {
                "name": name,
                "description": description,
                "parameters": {
                    "type": "object",
                    "properties": { argument: { "type": "string" } },
                    "required": [argument],
                },
            },
        })
    };
    json!([
        tool(
            "read_file",
            "Read a file of the repository and return its text.",
            "path"
        ),
        tool(
            "search_code",
            "Search the repository and return the matching lines.",
            "query"
        ),
        tool(
            "run_command",
            "Run a shell command in the repository and return its output.",
            "command"
        ),
    ])
}

fn opening(session: u64, words: &mut Words) -> Vec<Value> {
    let task = format!(
        "Task {session}: the nightly job \"{} {} {}\" fails. Find the cause in the repository, fix it and confirm the fix with the tests. Start by looking at the files.",
        words.word(),
        words.word(),
        words.word(),
    );
    vec![
        json!({ "role": "system", "content": SYSTEM }),
        json!({ "role": "user", "content": task }),
    ]
}

fn estimate(messages: &[Value]) -> u64 {
    let characters: usize = messages
        .iter()
        .map(|message| message.to_string().len())
        .sum();
    u64::try_from(characters / CHARACTERS_PER_TOKEN).unwrap_or(u64::MAX)
}

fn extend(messages: &mut Vec<Value>, answer: Answer, words: &mut Words, result_tokens: u32) {
    if answer.tool_calls.is_empty() {
        messages.push(json!({ "role": "assistant", "content": answer.content }));
        messages.push(json!({ "role": "user", "content": FOLLOW_UP }));
        return;
    }
    let calls: Vec<(String, Value)> = answer
        .tool_calls
        .into_iter()
        .enumerate()
        .map(|(position, call)| {
            let id = if call.id.is_empty() {
                format!("call-{}-{position}", messages.len())
            } else {
                call.id
            };
            let arguments = if serde_json::from_str::<Value>(&call.arguments).is_ok() {
                call.arguments
            } else {
                "{}".to_owned()
            };
            let function = json!({ "name": call.name, "arguments": arguments });
            let call = json!({ "id": id, "type": "function", "function": function });
            (id, call)
        })
        .collect();
    messages.push(json!({
        "role": "assistant",
        "content": answer.content,
        "tool_calls": calls.iter().map(|(_, call)| call).collect::<Vec<_>>(),
    }));
    for (id, _) in calls {
        messages.push(json!({
            "role": "tool",
            "tool_call_id": id,
            "content": words.text(result_tokens),
        }));
    }
}

async fn session(shared: &Shared, id: u64) -> bool {
    let mut words = Words(id);
    let mut messages = opening(id, &mut words);
    for _ in 0..shared.drill.turns {
        let answer = match shared.endpoint.ask(&shared.request(&messages)).await {
            Ok(answer) => answer,
            Err(failure) => {
                shared.log(Event::Refused(failure));
                return false;
            }
        };
        let sample = Sample {
            first_token: answer.first_token,
            total: answer.total,
            prompt_tokens: answer.prompt_tokens.unwrap_or_else(|| estimate(&messages)),
            output_tokens: answer.output_tokens.unwrap_or(answer.pieces),
            tool_call: !answer.tool_calls.is_empty(),
            estimated: answer.prompt_tokens.is_none() || answer.output_tokens.is_none(),
        };
        let context = sample.prompt_tokens + sample.output_tokens;
        shared.log(Event::Answered(sample));
        extend(
            &mut messages,
            answer,
            &mut words,
            shared.drill.tool_result_tokens,
        );
        if context > shared.drill.max_context_tokens {
            break;
        }
    }
    true
}

async fn worker(shared: &Shared) {
    loop {
        let id = shared.sessions.fetch_add(1, Ordering::Relaxed);
        shared.log(Event::Started);
        if session(shared, id).await {
            shared.log(Event::Finished);
        } else {
            shared.log(Event::Failed);
            tokio::time::sleep(shared.drill.failure_pause_seconds.duration()).await;
        }
    }
}

#[derive(Debug, Default, Serialize)]
pub struct StepStats {
    pub concurrency: u32,
    pub seconds: f64,
    pub sessions_started: usize,
    pub sessions_finished: usize,
    pub sessions_failed: usize,
    pub requests: usize,
    pub succeeded: usize,
    pub success_percent: f64,
    pub tool_call_answers: usize,
    pub errors: BTreeMap<String, usize>,
    pub first_token_p50_seconds: Option<f64>,
    pub first_token_p95_seconds: Option<f64>,
    pub answer_p50_seconds: Option<f64>,
    pub answer_p95_seconds: Option<f64>,
    pub output_tokens_per_second_per_request_p50: Option<f64>,
    pub output_tokens_per_second_total: f64,
    pub prompt_tokens_p50: Option<u64>,
    pub prompt_tokens_p95: Option<u64>,
    pub held: bool,
}

#[derive(Default)]
struct Findings {
    tally: Tally,
    first_messages: BTreeMap<String, String>,
    estimated: bool,
}

fn number(count: usize) -> f64 {
    f64::from(u32::try_from(count).unwrap_or(u32::MAX))
}

fn tokens(count: u64) -> f64 {
    f64::from(u32::try_from(count).unwrap_or(u32::MAX))
}

fn spread(mut durations: Vec<Duration>) -> (Option<f64>, Option<f64>) {
    durations.sort_unstable();
    let at = |percent| percentile(&durations, percent).map(|d| d.as_secs_f64());
    (at(50), at(95))
}

impl StepStats {
    fn new(
        concurrency: u32,
        elapsed: Duration,
        events: Vec<Event>,
        drill: &AgenticRamp,
        findings: &mut Findings,
    ) -> Self {
        let mut stats = Self {
            concurrency,
            seconds: elapsed.as_secs_f64(),
            ..Self::default()
        };
        let mut samples = Vec::new();
        for event in events {
            match event {
                Event::Started => stats.sessions_started += 1,
                Event::Finished => stats.sessions_finished += 1,
                Event::Failed => stats.sessions_failed += 1,
                Event::Answered(sample) => samples.push(sample),
                Event::Refused(failure) => {
                    let kind = failure.kind();
                    findings.tally.push(Record {
                        flow: "answer",
                        elapsed: Duration::ZERO,
                        ok: false,
                        reason: Some(kind.clone()),
                    });
                    findings
                        .first_messages
                        .entry(kind.clone())
                        .or_insert_with(|| failure.message().to_owned());
                    *stats.errors.entry(kind).or_insert(0) += 1;
                }
            }
        }
        for sample in &samples {
            for (flow, elapsed) in [
                ("answer", sample.total),
                ("first_token", sample.first_token),
            ] {
                findings.tally.push(Record {
                    flow,
                    elapsed,
                    ok: true,
                    reason: None,
                });
            }
            findings.estimated |= sample.estimated;
        }
        stats.succeeded = samples.len();
        stats.requests = samples.len() + stats.errors.values().sum::<usize>();
        if stats.requests > 0 {
            stats.success_percent = number(stats.succeeded) * 100.0 / number(stats.requests);
        }
        stats.tool_call_answers = samples.iter().filter(|sample| sample.tool_call).count();
        (stats.first_token_p50_seconds, stats.first_token_p95_seconds) =
            spread(samples.iter().map(|sample| sample.first_token).collect());
        (stats.answer_p50_seconds, stats.answer_p95_seconds) =
            spread(samples.iter().map(|sample| sample.total).collect());
        let mut rates: Vec<f64> = samples
            .iter()
            .filter_map(|sample| {
                let writing = sample.total.saturating_sub(sample.first_token);
                (sample.output_tokens > 1 && !writing.is_zero())
                    .then(|| tokens(sample.output_tokens - 1) / writing.as_secs_f64())
            })
            .collect();
        rates.sort_unstable_by(f64::total_cmp);
        stats.output_tokens_per_second_per_request_p50 = percentile(&rates, 50);
        let output: u64 = samples.iter().map(|sample| sample.output_tokens).sum();
        if stats.seconds > 0.0 {
            stats.output_tokens_per_second_total = tokens(output) / stats.seconds;
        }
        let mut prompts: Vec<u64> = samples.iter().map(|sample| sample.prompt_tokens).collect();
        prompts.sort_unstable();
        stats.prompt_tokens_p50 = percentile(&prompts, 50);
        stats.prompt_tokens_p95 = percentile(&prompts, 95);
        stats.held = stats.rules(drill).iter().all(|(_, passed)| *passed);
        stats
    }

    fn rules(&self, drill: &AgenticRamp) -> [(String, bool); 2] {
        let step = self.concurrency;
        let minimum = f64::from(drill.min_success_percent.get());
        let limit = drill.max_first_token_p95_seconds;
        let success = (
            format!(
                "step {step}: success {:.1} % of {} requests is at least {minimum} %",
                self.success_percent, self.requests
            ),
            self.requests > 0 && self.success_percent >= minimum,
        );
        let first_token = match self.first_token_p95_seconds {
            Some(p95) => (
                format!("step {step}: first token p95 {p95:.2} s is at most {limit}"),
                p95 <= limit.duration().as_secs_f64(),
            ),
            None => (
                format!(
                    "step {step}: first token p95 is at most {limit}, but no request succeeded"
                ),
                false,
            ),
        };
        [success, first_token]
    }
}

pub async fn run(drill: AgenticRamp, bearer: Bearer) -> Result<DrillReport, DrillError> {
    drill.check()?;
    let endpoint = Endpoint::new(
        &drill.base_url,
        bearer.0,
        drill.request_timeout_seconds.duration(),
    )?;
    let shared = Arc::new(Shared {
        endpoint,
        drill,
        tools: tools(),
        sessions: AtomicU64::new(1),
        events: Mutex::new(Vec::new()),
    });
    let drill = &shared.drill;
    let first = opening(0, &mut Words(0));
    if let Err(failure) = shared.endpoint.ask(&shared.request(&first)).await {
        return Err(DrillError::Setup(format!(
            "the first request to {} failed ({}): {}; the ramp did not start",
            drill.base_url,
            failure.kind(),
            failure.message()
        )));
    }

    let mut findings = Findings::default();
    let mut steps: Vec<StepStats> = Vec::new();
    let mut workers = JoinSet::new();
    let mut running = 0_u32;
    for &concurrency in &drill.steps {
        let fresh = usize::try_from(concurrency - running).unwrap_or(usize::MAX);
        for position in 0..fresh {
            let shared = Arc::clone(&shared);
            let wait = arrival(Some(shared.drill.ramp_seconds), position, fresh);
            workers.spawn(async move {
                tokio::time::sleep(wait).await;
                worker(&shared).await;
            });
        }
        running = concurrency;
        let began = Instant::now();
        tokio::time::sleep(drill.step_seconds.duration()).await;
        let stats = StepStats::new(
            concurrency,
            began.elapsed(),
            shared.take(),
            drill,
            &mut findings,
        );
        println!(
            "step {concurrency}: {} requests, {:.1} % succeeded, {}",
            stats.requests,
            stats.success_percent,
            if stats.held { "held" } else { "did not hold" }
        );
        let held = stats.held;
        steps.push(stats);
        if !held {
            break;
        }
    }
    workers.shutdown().await;
    Ok(report(drill, steps, &findings))
}

fn report(drill: &AgenticRamp, steps: Vec<StepStats>, findings: &Findings) -> DrillReport {
    let mut report = DrillReport {
        drill: "agentic-ramp",
        host: drill.base_url.to_string(),
        flows: findings.tally.summaries(),
        measures: BTreeMap::new(),
        notes: Vec::new(),
        checks: Vec::new(),
        steps: Vec::new(),
        passed: false,
    };
    for stats in &steps {
        for (rule, passed) in stats.rules(drill) {
            report.check(rule, passed);
        }
    }
    let last_good = steps.iter().rev().find(|stats| stats.held);
    report.measure(
        "last_good_concurrency",
        last_good.map_or(0.0, |stats| f64::from(stats.concurrency)),
    );
    report.note(match last_good {
        Some(stats) => format!("last good step: {} concurrent sessions", stats.concurrency),
        None => "last good step: none, the first step did not hold".to_owned(),
    });
    if let Some(stopped) = steps.last().filter(|stats| !stats.held) {
        let skipped: Vec<String> = drill
            .steps
            .iter()
            .filter(|step| **step > stopped.concurrency)
            .map(ToString::to_string)
            .collect();
        report.note(format!(
            "the ramp stopped at {} concurrent sessions; steps not run: {}",
            stopped.concurrency,
            if skipped.is_empty() {
                "none".to_owned()
            } else {
                skipped.join(", ")
            }
        ));
    }
    for (kind, message) in &findings.first_messages {
        report.note(format!("first {kind} failure said: {message}"));
    }
    if findings.estimated {
        report.note(
            "the endpoint sent no usage figures for some answers; their token counts are estimates (4 characters a prompt token, one streamed piece an output token)"
                .to_owned(),
        );
    }
    report.steps = steps;
    report
}

pub fn table(f: &mut fmt::Formatter<'_>, steps: &[StepStats]) -> fmt::Result {
    writeln!(
        f,
        "{:>5} {:>8} {:>8} {:>8} {:>8} {:>10} {:>10} {:>10} {:>10} {:>10} {:>10} {:>10} {:>11}",
        "step",
        "started",
        "finished",
        "requests",
        "success",
        "first p50",
        "first p95",
        "answer p50",
        "answer p95",
        "tok/s each",
        "tok/s all",
        "prompt p50",
        "prompt p95"
    )?;
    let seconds = |value: Option<f64>| value.map_or_else(|| "-".to_owned(), |v| format!("{v:.2}"));
    let count = |value: Option<u64>| value.map_or_else(|| "-".to_owned(), |v| v.to_string());
    for stats in steps {
        writeln!(
            f,
            "{:>5} {:>8} {:>8} {:>8} {:>7.1}% {:>10} {:>10} {:>10} {:>10} {:>10} {:>10.1} {:>10} {:>11}",
            stats.concurrency,
            stats.sessions_started,
            stats.sessions_finished,
            stats.requests,
            stats.success_percent,
            seconds(stats.first_token_p50_seconds),
            seconds(stats.first_token_p95_seconds),
            seconds(stats.answer_p50_seconds),
            seconds(stats.answer_p95_seconds),
            stats
                .output_tokens_per_second_per_request_p50
                .map_or_else(|| "-".to_owned(), |v| format!("{v:.1}")),
            stats.output_tokens_per_second_total,
            count(stats.prompt_tokens_p50),
            count(stats.prompt_tokens_p95),
        )?;
        for (kind, count) in &stats.errors {
            writeln!(f, "    {count} x {kind}")?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::path::Path;
    use std::time::Duration;

    use serde_json::{Value, json};

    use super::turn::{Answer, Failure, ToolCall};
    use super::{AgenticRamp, Bearer, Event, Findings, Sample, StepStats, Words, extend, opening};
    use crate::drill::{DrillError, parse};

    const SMALLEST: &str = r#"
        base_url = "https://models.example.org/v1"
        model = "campus-chat"
    "#;

    fn answered(first_token: u64, total: u64, prompt_tokens: u64) -> Event {
        Event::Answered(Sample {
            first_token: Duration::from_millis(first_token),
            total: Duration::from_millis(total),
            prompt_tokens,
            output_tokens: 101,
            tool_call: true,
            estimated: false,
        })
    }

    #[test]
    fn fills_in_the_defaults_of_the_task() -> Result<(), DrillError> {
        let drill: AgenticRamp = parse(SMALLEST, Path::new("agentic.toml"))?;

        assert_eq!(drill.steps, [25, 50, 100, 200, 400]);
        assert_eq!(drill.step_seconds.duration(), Duration::from_secs(300));
        assert_eq!(drill.turns, 20);
        assert_eq!(drill.tool_result_tokens, 1_500);
        assert_eq!(drill.max_context_tokens, 60_000);
        assert_eq!(drill.min_success_percent.get(), 90);
        assert_eq!(
            drill.max_first_token_p95_seconds.duration(),
            Duration::from_secs(30)
        );
        assert!(!drill.enable_thinking);
        drill.check()
    }

    #[test]
    fn the_shipped_scenario_spells_out_the_defaults() -> Result<(), DrillError> {
        let path = Path::new("scenarios/agentic-ramp.toml");
        let shipped: AgenticRamp = parse(include_str!("../../scenarios/agentic-ramp.toml"), path)?;
        let defaults: AgenticRamp = parse(SMALLEST, path)?;

        assert_eq!(shipped.steps, defaults.steps);
        assert_eq!(shipped.step_seconds, defaults.step_seconds);
        assert_eq!(shipped.ramp_seconds, defaults.ramp_seconds);
        assert_eq!(shipped.turns, defaults.turns);
        assert_eq!(shipped.tool_result_tokens, defaults.tool_result_tokens);
        assert_eq!(shipped.max_context_tokens, defaults.max_context_tokens);
        assert_eq!(shipped.max_output_tokens, defaults.max_output_tokens);
        assert_eq!(shipped.enable_thinking, defaults.enable_thinking);
        assert_eq!(
            shipped.request_timeout_seconds,
            defaults.request_timeout_seconds
        );
        assert_eq!(
            shipped.failure_pause_seconds,
            defaults.failure_pause_seconds
        );
        assert_eq!(shipped.min_success_percent, defaults.min_success_percent);
        assert_eq!(
            shipped.max_first_token_p95_seconds,
            defaults.max_first_token_p95_seconds
        );
        shipped.check()
    }

    #[test]
    fn refuses_a_ramp_that_does_not_rise() -> Result<(), DrillError> {
        let text = format!("{SMALLEST}\nsteps = [50, 25]");
        let drill: AgenticRamp = parse(&text, Path::new("agentic.toml"))?;

        assert!(matches!(drill.check(), Err(DrillError::Setup(_))));
        Ok(())
    }

    #[test]
    fn refuses_an_empty_token_file_without_printing_a_token() {
        assert!(matches!(Bearer::parse(" \n"), Err(DrillError::Setup(_))));
        let refused = Bearer::parse("synthetic\ntoken")
            .err()
            .map(|e| e.to_string());

        assert!(refused.is_some_and(|message| !message.contains("synthetic")));
    }

    #[test]
    fn gives_each_session_its_own_text() {
        let first = Words(1).text(40);
        let second = Words(2).text(40);

        assert_ne!(first, second);
        assert_eq!(first.split_whitespace().count(), 40);
        assert_ne!(
            opening(1, &mut Words(1))[1]["content"],
            opening(2, &mut Words(2))[1]["content"]
        );
    }

    #[test]
    fn answers_every_tool_call_and_repairs_broken_arguments() {
        let mut messages = vec![json!({ "role": "user", "content": "start" })];
        let answer = Answer {
            tool_calls: vec![
                ToolCall {
                    id: "call-a".to_owned(),
                    name: "read_file".to_owned(),
                    arguments: r#"{"path":"a.py"}"#.to_owned(),
                },
                ToolCall {
                    id: String::new(),
                    name: "run_command".to_owned(),
                    arguments: r#"{"command":"ls"#.to_owned(),
                },
            ],
            ..Answer::default()
        };

        extend(&mut messages, answer, &mut Words(7), 30);

        assert_eq!(messages.len(), 4);
        let calls = &messages[1]["tool_calls"];
        assert_eq!(calls[0]["function"]["arguments"], r#"{"path":"a.py"}"#);
        assert_eq!(calls[1]["function"]["arguments"], "{}");
        assert_eq!(messages[2]["tool_call_id"], "call-a");
        assert_eq!(messages[3]["tool_call_id"], calls[1]["id"]);
        assert_eq!(
            messages[3]["content"]
                .as_str()
                .map(|text| text.split_whitespace().count()),
            Some(30)
        );
    }

    #[test]
    fn follows_a_text_answer_with_a_short_user_message() {
        let mut messages = Vec::new();
        let answer = Answer {
            content: "I read the file.".to_owned(),
            ..Answer::default()
        };

        extend(&mut messages, answer, &mut Words(7), 30);

        let roles: Vec<&Value> = messages.iter().map(|message| &message["role"]).collect();
        assert_eq!(roles, ["assistant", "user"]);
    }

    #[test]
    fn summarises_a_step_and_holds_it_inside_the_limits() -> Result<(), DrillError> {
        let drill: AgenticRamp = parse(SMALLEST, Path::new("agentic.toml"))?;
        let mut events = vec![Event::Started, Event::Started, Event::Finished];
        events.extend((1..=19).map(|n| answered(100 * n, 100 * n + 2_000, 1_000 * n)));
        events.push(Event::Refused(Failure::Timeout));
        events.push(Event::Failed);
        let mut findings = Findings::default();

        let stats = StepStats::new(25, Duration::from_secs(10), events, &drill, &mut findings);

        assert_eq!((stats.sessions_started, stats.sessions_finished), (2, 1));
        assert_eq!((stats.requests, stats.succeeded), (20, 19));
        assert_eq!(stats.errors.get("timeout"), Some(&1));
        assert_eq!(stats.first_token_p50_seconds, Some(1.0));
        assert_eq!(stats.first_token_p95_seconds, Some(1.9));
        assert_eq!(stats.answer_p95_seconds, Some(3.9));
        assert_eq!(stats.output_tokens_per_second_per_request_p50, Some(50.0));
        assert!((stats.output_tokens_per_second_total - 191.9).abs() < 1e-9);
        assert_eq!(
            (stats.prompt_tokens_p50, stats.prompt_tokens_p95),
            (Some(10_000), Some(19_000))
        );
        assert!(stats.held);
        assert_eq!(findings.tally.summaries().len(), 2);
        Ok(())
    }

    #[test]
    fn does_not_hold_a_step_with_a_slow_first_token() -> Result<(), DrillError> {
        let drill: AgenticRamp = parse(SMALLEST, Path::new("agentic.toml"))?;
        let events = vec![answered(31_000, 40_000, 900), answered(500, 900, 900)];

        let stats = StepStats::new(
            50,
            Duration::from_secs(10),
            events,
            &drill,
            &mut Findings::default(),
        );

        assert!(!stats.held);
        let rules = stats.rules(&drill);
        assert!(rules[0].1);
        assert_eq!(
            rules[1],
            (
                "step 50: first token p95 31.00 s is at most 30.00 s".to_owned(),
                false
            )
        );
        Ok(())
    }

    #[test]
    fn does_not_hold_a_step_below_the_success_floor() -> Result<(), DrillError> {
        let drill: AgenticRamp = parse(SMALLEST, Path::new("agentic.toml"))?;
        let mut events: Vec<Event> = (0..8).map(|_| answered(100, 900, 900)).collect();
        events.push(Event::Refused(Failure::Status {
            status: 503,
            message: "busy".to_owned(),
        }));
        events.push(Event::Refused(Failure::ContextLength(
            "too long".to_owned(),
        )));
        let mut findings = Findings::default();

        let stats = StepStats::new(100, Duration::from_secs(10), events, &drill, &mut findings);

        assert!(!stats.held);
        assert_eq!(stats.errors.get("http 503"), Some(&1));
        assert_eq!(stats.errors.get("context length"), Some(&1));
        assert_eq!(
            findings.first_messages.get("http 503").map(String::as_str),
            Some("busy")
        );
        Ok(())
    }
}
