use std::num::NonZeroU32;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use serde::{Deserialize, Deserializer};
use serde_json::Value;
use serde_json::value::RawValue;
use studio_documents::{Kind, sniff};
use studio_ports::inference::{
    ChatMessage, ModelId, Role, Thinking, ToolCall, ToolChatMessage, ToolChoice, ToolDefinition,
};

use crate::error::GatewayError;
use crate::sampling::Asked;
use crate::service::Question;
use crate::tools::{Limits, MAX_TOOL_NAME_CHARS, Shaping, ToolUse, schema_bytes, tool_name};

const PART_SEPARATOR: &str = "\n";
const NO_ARGUMENTS: &str = "{}";
const IMAGE_TYPES: [&str; 4] = ["image/png", "image/jpeg", "image/webp", "image/gif"];
const PDF_TYPE: &str = "application/pdf";
const DOCX_TYPE: &str = "application/vnd.openxmlformats-officedocument.wordprocessingml.document";
const MAX_NAME_CHARS: usize = 120;
const READING_LIMIT: Duration = Duration::from_secs(20);
static READING: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);

#[derive(Deserialize)]
pub struct ChatCompletionBody {
    model: String,
    messages: Vec<MessageBody>,
    #[serde(default)]
    max_tokens: Option<u32>,
    #[serde(default)]
    max_completion_tokens: Option<u32>,
    #[serde(default, deserialize_with = "null_as_default")]
    stream: bool,
    #[serde(default)]
    stream_options: Option<StreamOptions>,
    #[serde(default)]
    tools: Option<Vec<ToolBody>>,
    #[serde(default)]
    tool_choice: Option<Value>,
    #[serde(default)]
    parallel_tool_calls: Option<bool>,
    #[serde(default)]
    chat_template_kwargs: Option<TemplateKwargs>,
    #[serde(default)]
    enable_thinking: Option<bool>,
    #[serde(default)]
    reasoning_effort: Option<String>,
    #[serde(default)]
    temperature: Option<f64>,
    #[serde(default)]
    top_p: Option<f64>,
    #[serde(default)]
    top_k: Option<i64>,
    #[serde(default)]
    stop: Option<Value>,
    #[serde(default)]
    seed: Option<i64>,
    #[serde(default)]
    response_format: Option<Value>,
    #[serde(default)]
    n: Option<u32>,
    #[serde(default, deserialize_with = "null_as_default")]
    logprobs: bool,
    #[serde(default)]
    top_logprobs: Option<u32>,
}

#[derive(Deserialize)]
pub struct CompletionBody {
    model: String,
    prompt: Value,
    #[serde(default)]
    max_tokens: Option<u32>,
    #[serde(default, deserialize_with = "null_as_default")]
    stream: bool,
    #[serde(default)]
    stream_options: Option<StreamOptions>,
    #[serde(default)]
    temperature: Option<f64>,
    #[serde(default)]
    top_p: Option<f64>,
    #[serde(default)]
    top_k: Option<i64>,
    #[serde(default)]
    stop: Option<Value>,
    #[serde(default)]
    seed: Option<i64>,
    #[serde(default)]
    n: Option<u32>,
    #[serde(default)]
    logprobs: Option<Value>,
    #[serde(default)]
    suffix: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    echo: bool,
    #[serde(default)]
    best_of: Option<u32>,
}

#[derive(Deserialize)]
struct TemplateKwargs {
    #[serde(default)]
    enable_thinking: Option<bool>,
}

#[derive(Deserialize)]
struct StreamOptions {
    #[serde(default, deserialize_with = "null_as_default")]
    include_usage: bool,
}

#[derive(Deserialize)]
struct MessageBody {
    role: Speaker,
    #[serde(default)]
    content: Option<ContentBody>,
    #[serde(default)]
    tool_calls: Option<Vec<CallBody>>,
    #[serde(default)]
    tool_call_id: Option<String>,
}

#[derive(Clone, Copy, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Speaker {
    System,
    Developer,
    User,
    Assistant,
    Tool,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ContentBody {
    Text(String),
    Parts(Vec<PartBody>),
}

#[derive(Deserialize)]
struct PartBody {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    image_url: Option<ImageUrlBody>,
    #[serde(default)]
    file: Option<FileBody>,
}

#[derive(Deserialize)]
struct ImageUrlBody {
    url: String,
}

#[derive(Deserialize)]
struct FileBody {
    #[serde(default)]
    filename: Option<String>,
    #[serde(default)]
    file_data: Option<String>,
    #[serde(default)]
    file_id: Option<String>,
}

#[derive(Default)]
pub(crate) struct Said {
    text: String,
    images: Vec<String>,
}

#[derive(Default)]
pub(crate) struct Counted {
    pub(crate) images: usize,
    pub(crate) files: usize,
}

#[derive(Deserialize)]
struct CallBody {
    #[serde(default)]
    id: Option<String>,
    #[serde(rename = "type", default)]
    kind: Option<String>,
    function: CalledBody,
}

#[derive(Deserialize)]
struct CalledBody {
    name: String,
    #[serde(default)]
    arguments: Option<Value>,
}

#[derive(Deserialize)]
struct ToolBody {
    #[serde(rename = "type", default)]
    kind: Option<String>,
    #[serde(default)]
    function: Option<FunctionBody>,
}

#[derive(Deserialize)]
struct FunctionBody {
    name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    parameters: Option<Box<RawValue>>,
    #[serde(default)]
    strict: Option<bool>,
}

pub(crate) fn null_as_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de> + Default,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

#[derive(Clone, Copy)]
pub struct Shape {
    pub stream: bool,
    pub usage_chunk: bool,
}

pub(crate) fn invalid(message: String) -> GatewayError {
    GatewayError::InvalidRequest(message)
}

pub(crate) fn model_of(name: String) -> Result<ModelId, GatewayError> {
    ModelId::new(name).map_err(|error| invalid(format!("{error}.")))
}

pub(crate) fn conversation_length(count: usize, limits: Limits) -> Result<(), GatewayError> {
    if count == 0 {
        return Err(invalid(
            "The conversation has no messages. Send at least one user message.".to_owned(),
        ));
    }
    if count > limits.messages {
        return Err(invalid(format!(
            "The conversation has {count} messages; the gateway accepts at most {} in one request. Summarise the earlier turns or start a new conversation.",
            limits.messages
        )));
    }
    Ok(())
}

pub(crate) fn requested(limit: Option<u32>) -> Result<Option<NonZeroU32>, GatewayError> {
    match limit {
        None => Ok(None),
        Some(limit) => Ok(Some(NonZeroU32::new(limit).ok_or_else(|| {
            invalid(
                "max_tokens must be at least 1; leave it out to get this lab's full allowance."
                    .to_owned(),
            )
        })?)),
    }
}

fn one_answer(n: Option<u32>) -> Result<(), GatewayError> {
    match n {
        None | Some(1) => Ok(()),
        Some(n) => Err(invalid(format!(
            "n is {n}; the gateway returns one answer per request. Leave n out, or send {n} requests."
        ))),
    }
}

fn stops(stop: Option<Value>) -> Result<Vec<String>, GatewayError> {
    let refused = || invalid("stop must be a piece of text or a list of texts.".to_owned());
    match stop {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::String(stop)) => Ok(vec![stop]),
        Some(Value::Array(items)) => items
            .into_iter()
            .map(|item| match item {
                Value::String(stop) => Ok(stop),
                _ => Err(refused()),
            })
            .collect(),
        Some(_) => Err(refused()),
    }
}

fn response_format(asked: Option<Value>, limits: Limits) -> Result<Option<String>, GatewayError> {
    let Some(format) = asked.filter(|format| !format.is_null()) else {
        return Ok(None);
    };
    let unreadable = || {
        invalid(
            "response_format must be {\"type\": \"text\"}, {\"type\": \"json_object\"} or {\"type\": \"json_schema\", \"json_schema\": {\"name\": ..., \"schema\": {...}}}."
                .to_owned(),
        )
    };
    match format.get("type").and_then(Value::as_str) {
        Some("text") => return Ok(None),
        Some("json_object") => {}
        Some("json_schema")
            if format
                .get("json_schema")
                .and_then(|schema| schema.get("schema"))
                .is_some_and(Value::is_object) => {}
        _ => return Err(unreadable()),
    }
    let text = format.to_string();
    if text.len() > limits.tool_schema_bytes {
        return Err(invalid(format!(
            "The response_format is {} bytes; the gateway accepts at most {}, the same as for tool definitions.",
            text.len(),
            limits.tool_schema_bytes
        )));
    }
    Ok(Some(text))
}

fn effort(asked: Option<&str>) -> Result<Option<bool>, GatewayError> {
    match asked {
        None => Ok(None),
        Some("none") => Ok(Some(false)),
        Some("minimal" | "low" | "medium" | "high" | "xhigh") => Ok(Some(true)),
        Some(other) => Err(invalid(format!(
            "reasoning_effort {other:?} is not one the gateway knows; use \"none\" to turn thinking off, or \"low\", \"medium\" or \"high\" to turn it on."
        ))),
    }
}

pub async fn question(
    body: ChatCompletionBody,
    limits: Limits,
) -> Result<(Question, Shape), GatewayError> {
    let model = model_of(body.model)?;
    conversation_length(body.messages.len(), limits)?;
    one_answer(body.n)?;
    if body.logprobs || body.top_logprobs.is_some_and(|count| count > 0) {
        return Err(invalid(
            "logprobs are not returned by this gateway; send the request without logprobs and top_logprobs.".to_owned(),
        ));
    }
    let requested = requested(body.max_completion_tokens.or(body.max_tokens))?;
    let thinking = thinking(
        body.chat_template_kwargs
            .and_then(|kwargs| kwargs.enable_thinking),
        body.enable_thinking
            .or(effort(body.reasoning_effort.as_deref())?),
    )?;
    let sampling = Asked {
        temperature: body.temperature,
        top_p: body.top_p,
        top_k: body.top_k,
        stop: stops(body.stop)?,
        seed: body.seed,
        response_format: response_format(body.response_format, limits)?,
        thinking_budget: None,
    }
    .checked("stop")?;
    let tools = tools(body.tools.unwrap_or_default(), limits)?;
    let choice = choice(body.tool_choice, &tools)?;
    let mut counted = Counted::default();
    let mut messages = Vec::with_capacity(body.messages.len());
    for (index, message) in body.messages.into_iter().enumerate() {
        messages.push(turn(index, message, limits, &mut counted).await?);
    }
    Ok((
        Question {
            model,
            messages,
            requested,
            tools: ToolUse {
                tools,
                choice,
                parallel: body.parallel_tool_calls,
            },
            shaping: Shaping {
                thinking,
                sampling,
                completion: false,
            },
            attachments: counted.images + counted.files > 0,
        },
        Shape {
            stream: body.stream,
            usage_chunk: body
                .stream_options
                .is_some_and(|options| options.include_usage),
        },
    ))
}

pub fn completion(body: CompletionBody) -> Result<(Question, Shape), GatewayError> {
    let model = model_of(body.model)?;
    one_answer(body.n)?;
    one_answer(body.best_of)?;
    if body.logprobs.is_some_and(|logprobs| !logprobs.is_null()) || body.echo {
        return Err(invalid(
            "logprobs and echo are not supported by this gateway; send the request without them."
                .to_owned(),
        ));
    }
    if body.suffix.is_some_and(|suffix| !suffix.is_empty()) {
        return Err(invalid(
            "suffix is not supported; put the whole fill-in-the-middle prompt in prompt, in the model's own format.".to_owned(),
        ));
    }
    let prompt = match body.prompt {
        Value::String(prompt) => prompt,
        Value::Array(mut items)
            if items.len() == 1 && items.first().is_some_and(Value::is_string) =>
        {
            items
                .pop()
                .and_then(|item| item.as_str().map(str::to_owned))
                .unwrap_or_default()
        }
        _ => {
            return Err(invalid(
                "prompt must be one piece of text. Token ids and lists of prompts are not accepted.".to_owned(),
            ));
        }
    };
    if prompt.is_empty() {
        return Err(invalid(
            "prompt is empty; send the text to continue.".to_owned(),
        ));
    }
    let sampling = Asked {
        temperature: body.temperature,
        top_p: body.top_p,
        top_k: body.top_k,
        stop: stops(body.stop)?,
        seed: body.seed,
        response_format: None,
        thinking_budget: None,
    }
    .checked("stop")?;
    Ok((
        Question {
            model,
            messages: vec![ToolChatMessage::Text(ChatMessage {
                role: Role::User,
                content: prompt,
                images: Vec::new(),
            })],
            requested: requested(body.max_tokens)?,
            tools: ToolUse::default(),
            shaping: Shaping {
                thinking: Thinking::ModelDefault,
                sampling,
                completion: true,
            },
            attachments: false,
        },
        Shape {
            stream: body.stream,
            usage_chunk: body
                .stream_options
                .is_some_and(|options| options.include_usage),
        },
    ))
}

fn thinking(templated: Option<bool>, plain: Option<bool>) -> Result<Thinking, GatewayError> {
    match (templated, plain) {
        (Some(templated), Some(plain)) if templated != plain => Err(invalid(
            "chat_template_kwargs.enable_thinking and enable_thinking disagree; send one of them."
                .to_owned(),
        )),
        (Some(true), _) | (None, Some(true)) => Ok(Thinking::On),
        (Some(false), _) | (None, Some(false)) => Ok(Thinking::Off),
        (None, None) => Ok(Thinking::ModelDefault),
    }
}

fn tools(offered: Vec<ToolBody>, limits: Limits) -> Result<Vec<ToolDefinition>, GatewayError> {
    checked_tools(offered.len(), limits)?;
    let tools: Vec<ToolDefinition> = offered
        .into_iter()
        .enumerate()
        .map(|(index, tool)| definition(index, tool))
        .collect::<Result<_, _>>()?;
    schema_size(&tools, limits)?;
    Ok(tools)
}

pub(crate) fn checked_tools(offered: usize, limits: Limits) -> Result<(), GatewayError> {
    if offered > limits.tools {
        return Err(invalid(format!(
            "The request offers {offered} tools; the gateway accepts at most {}. Send fewer tools, or ask an administrator to raise \"Most tools in one API request\".",
            limits.tools
        )));
    }
    Ok(())
}

pub(crate) fn schema_size(tools: &[ToolDefinition], limits: Limits) -> Result<(), GatewayError> {
    let bytes = tools
        .iter()
        .map(schema_bytes)
        .fold(0, usize::saturating_add);
    if bytes > limits.tool_schema_bytes {
        return Err(invalid(format!(
            "The tool definitions are {bytes} bytes together; the gateway accepts at most {}. Send fewer tools or shorter descriptions and schemas, or ask an administrator to raise \"Most tool definition text in one API request\".",
            limits.tool_schema_bytes
        )));
    }
    Ok(())
}

fn definition(index: usize, tool: ToolBody) -> Result<ToolDefinition, GatewayError> {
    if let Some(kind) = tool.kind.as_deref().filter(|kind| *kind != "function") {
        return Err(invalid(format!(
            "tools[{index}] has type {kind:?}; the gateway accepts function tools only."
        )));
    }
    let function = tool.function.ok_or_else(|| {
        invalid(format!(
            "tools[{index}] has no function; give it a name and the JSON schema of its parameters."
        ))
    })?;
    named_tool(
        index,
        &function.name,
        function.description,
        function.parameters,
        function.strict,
    )
}

pub(crate) fn named_tool(
    index: usize,
    name: &str,
    description: Option<String>,
    parameters: Option<Box<RawValue>>,
    strict: Option<bool>,
) -> Result<ToolDefinition, GatewayError> {
    let name = tool_name(name)
        .ok_or_else(|| {
            invalid(format!(
                "tools[{index}] is named {name:?}; a function name is 1 to {MAX_TOOL_NAME_CHARS} letters, digits, underscores, hyphens and dots."
            ))
        })?
        .to_owned();
    let parameters = parameters.map(|schema| schema.get().to_owned());
    if parameters
        .as_deref()
        .is_some_and(|schema| !schema.trim_start().starts_with('{'))
    {
        return Err(invalid(format!(
            "The parameters of tool {name:?} must be a JSON schema object."
        )));
    }
    Ok(ToolDefinition {
        name,
        description,
        parameters,
        strict,
    })
}

fn choice(
    asked: Option<Value>,
    tools: &[ToolDefinition],
) -> Result<Option<ToolChoice>, GatewayError> {
    let unreadable = || {
        invalid(
            "tool_choice must be \"none\", \"auto\", \"required\" or {\"type\": \"function\", \"function\": {\"name\": ...}}."
                .to_owned(),
        )
    };
    let choice = match asked {
        None | Some(Value::Null) => return Ok(None),
        Some(Value::String(mode)) => mode_of(&mode).ok_or_else(unreadable)?,
        Some(Value::Object(choice)) => match choice.get("type").and_then(Value::as_str) {
            Some("function") => choice
                .get("function")
                .and_then(|function| function.get("name"))
                .or_else(|| choice.get("name"))
                .and_then(Value::as_str)
                .map(|name| ToolChoice::Function(name.to_owned()))
                .ok_or_else(unreadable)?,
            Some(mode) => mode_of(mode).ok_or_else(unreadable)?,
            None => return Err(unreadable()),
        },
        Some(_) => return Err(unreadable()),
    };
    match &choice {
        ToolChoice::Required if tools.is_empty() => Err(invalid(
            "tool_choice is \"required\" but the request offers no tools.".to_owned(),
        )),
        ToolChoice::Function(name) if !tools.iter().any(|tool| tool.name == *name) => {
            Err(invalid(format!(
                "tool_choice names the function {name:?}, which is not among the tools of this request."
            )))
        }
        _ => Ok(Some(choice)),
    }
}

fn mode_of(mode: &str) -> Option<ToolChoice> {
    match mode {
        "none" => Some(ToolChoice::None),
        "auto" => Some(ToolChoice::Auto),
        "required" => Some(ToolChoice::Required),
        _ => None,
    }
}

async fn turn(
    index: usize,
    message: MessageBody,
    limits: Limits,
    counted: &mut Counted,
) -> Result<ToolChatMessage, GatewayError> {
    let from_user = matches!(message.role, Speaker::User);
    let content = match message.content {
        None => None,
        Some(content) => Some(said(index, content, from_user, limits, counted).await?),
    };
    let said = |role: Role, content: Option<Said>| {
        content
            .map(|content| {
                ToolChatMessage::Text(ChatMessage {
                    role,
                    content: content.text,
                    images: content.images,
                })
            })
            .ok_or_else(|| invalid(format!("messages[{index}] has no content.")))
    };
    let content_text = |content: Option<Said>| content.map(|said| said.text).unwrap_or_default();
    match message.role {
        Speaker::System | Speaker::Developer => said(Role::System, content),
        Speaker::User => said(Role::User, content),
        Speaker::Assistant => {
            let calls = calls(index, message.tool_calls.unwrap_or_default(), limits)?;
            let content = content_text(content);
            if calls.is_empty() {
                said(
                    Role::Assistant,
                    Some(Said {
                        text: content,
                        images: Vec::new(),
                    }),
                )
            } else {
                Ok(ToolChatMessage::Calls { content, calls })
            }
        }
        Speaker::Tool => {
            let call_id = message
                .tool_call_id
                .filter(|id| !id.trim().is_empty())
                .ok_or_else(|| {
                    invalid(format!(
                        "messages[{index}] is a tool result without a tool_call_id; give the id of the tool call it answers."
                    ))
                })?;
            Ok(ToolChatMessage::Result {
                call_id,
                content: content_text(content),
            })
        }
    }
}

async fn said(
    index: usize,
    content: ContentBody,
    from_user: bool,
    limits: Limits,
    counted: &mut Counted,
) -> Result<Said, GatewayError> {
    let parts = match content {
        ContentBody::Text(text) => {
            return Ok(Said {
                text,
                images: Vec::new(),
            });
        }
        ContentBody::Parts(parts) => parts,
    };
    let mut texts = Vec::with_capacity(parts.len());
    let mut images = Vec::new();
    for part in parts {
        match part.kind.as_str() {
            "text" | "input_text" | "output_text" => {
                texts.push(part.text.ok_or_else(|| {
                    invalid(format!("messages[{index}] has a text part without text."))
                })?);
            }
            "image_url" | "file" if !from_user => {
                return Err(invalid(format!(
                    "messages[{index}] has a {} part; only user messages may carry images and files.",
                    part.kind
                )));
            }
            "image_url" => {
                counted.images += 1;
                if counted.images > limits.images {
                    return Err(too_many_images(limits.images));
                }
                images.push(image(index, part.image_url, limits)?);
            }
            "file" => {
                counted.files += 1;
                texts.push(file(index, part.file, limits).await?);
            }
            kind => {
                return Err(invalid(format!(
                    "messages[{index}] has a content part of type {kind:?}, which the gateway does not accept. Send text, images as image_url parts, and PDF or Word files as file parts; audio is not read."
                )));
            }
        }
    }
    Ok(Said {
        text: texts.join(PART_SEPARATOR),
        images,
    })
}

pub(crate) fn too_many_images(most: usize) -> GatewayError {
    if most == 0 {
        return invalid(
            "Image input is turned off on this gateway. Send the request as text only.".to_owned(),
        );
    }
    invalid(format!(
        "The request holds more than {most} images; the gateway accepts at most {most} in one request. Send fewer images, or ask an administrator to raise \"Most images in one API request\"."
    ))
}

fn decoded(
    index: usize,
    url: &str,
    most_bytes: usize,
    what: &str,
) -> Result<(String, Vec<u8>), GatewayError> {
    let unreadable = || {
        invalid(format!(
            "messages[{index}] has a {what} that is not a base64 data URL; send it as data:<type>;base64,<data>."
        ))
    };
    let (header, data) = url
        .strip_prefix("data:")
        .and_then(|rest| rest.split_once(','))
        .ok_or_else(unreadable)?;
    let declared = header
        .strip_suffix(";base64")
        .ok_or_else(unreadable)?
        .to_ascii_lowercase();
    if data.len() / 4 * 3 > most_bytes.saturating_add(3) {
        return Err(too_large(index, what, most_bytes));
    }
    let bytes = STANDARD.decode(data).map_err(|_| unreadable())?;
    if bytes.len() > most_bytes {
        return Err(too_large(index, what, most_bytes));
    }
    Ok((declared, bytes))
}

fn too_large(index: usize, what: &str, most_bytes: usize) -> GatewayError {
    invalid(format!(
        "messages[{index}] has a {what} larger than {} MiB; send a smaller one.",
        most_bytes / (1024 * 1024)
    ))
}

fn image(index: usize, url: Option<ImageUrlBody>, limits: Limits) -> Result<String, GatewayError> {
    let url = url.map(|image| image.url).ok_or_else(|| {
        invalid(format!(
            "messages[{index}] has an image_url part without a url."
        ))
    })?;
    image_data(index, url, limits)
}

pub(crate) fn image_data(
    index: usize,
    url: String,
    limits: Limits,
) -> Result<String, GatewayError> {
    if !url.starts_with("data:") {
        return Err(invalid(format!(
            "messages[{index}] gives an image by link; the gateway does not fetch links. Send the image itself as a data URL: data:image/png;base64,<data>."
        )));
    }
    let (declared, bytes) = decoded(index, &url, limits.image_bytes, "image")?;
    if !IMAGE_TYPES.contains(&declared.as_str()) {
        return Err(invalid(format!(
            "messages[{index}] has an image of type {declared:?}; the gateway accepts PNG, JPEG, WebP and GIF images."
        )));
    }
    if studio_documents::image_type(&bytes) != Some(declared.as_str()) {
        return Err(invalid(format!(
            "messages[{index}] has an image declared as {declared} whose content is not a {declared} image."
        )));
    }
    Ok(url)
}

async fn file(
    index: usize,
    file: Option<FileBody>,
    limits: Limits,
) -> Result<String, GatewayError> {
    let file =
        file.ok_or_else(|| invalid(format!("messages[{index}] has a file part without a file.")))?;
    let Some(data) = file.file_data else {
        return Err(invalid(format!(
            "messages[{index}] has a file without file_data{}; the gateway keeps no uploaded files, so send the file itself as a data URL.",
            if file.file_id.is_some() {
                " (file_id is not supported)"
            } else {
                ""
            }
        )));
    };
    read_file(index, file.filename.as_deref(), &data, limits).await
}

pub(crate) async fn read_file(
    index: usize,
    name: Option<&str>,
    data: &str,
    limits: Limits,
) -> Result<String, GatewayError> {
    let name = file_name(name);
    let (declared, bytes) = decoded(index, data, limits.file_bytes, "file")?;
    let Ok(kind @ (Kind::Pdf | Kind::Docx)) = sniff(&bytes) else {
        return Err(invalid(format!(
            "messages[{index}] has the file {name:?}, which is not a PDF or Word (.docx) file. The gateway reads text from those two; send images as image_url parts and other files as text."
        )));
    };
    let expected = if kind == Kind::Pdf {
        PDF_TYPE
    } else {
        DOCX_TYPE
    };
    if declared != expected {
        return Err(invalid(format!(
            "messages[{index}] has the file {name:?} declared as {declared} whose content is a {}.",
            kind.label()
        )));
    }
    let extracted = tokio::time::timeout(READING_LIMIT, async {
        let _turn = READING.acquire().await.ok();
        tokio::task::spawn_blocking(move || studio_documents::extract(kind, &bytes)).await
    })
    .await
    .map_err(|_| {
        invalid(format!(
            "messages[{index}]: reading the file {name:?} took too long. Send fewer pages, or its text."
        ))
    })?
    .map_err(|_| invalid(format!("messages[{index}]: the file {name:?} could not be read.")))?
    .map_err(|refusal| invalid(format!("messages[{index}] has the file {name:?}: {}", refusal.message())))?;
    if extracted.textless || extracted.text.trim().is_empty() {
        return Err(invalid(format!(
            "messages[{index}] has the file {name:?}, in which no text was found. It may be a scanned document; the gateway does not read text from page images, so send the pages as images instead."
        )));
    }
    Ok(studio_documents::describe(kind, &name, &extracted))
}

pub(crate) fn file_name(name: Option<&str>) -> String {
    let cleaned: String = name
        .unwrap_or_default()
        .chars()
        .filter(|character| !character.is_control() && *character != '"')
        .take(MAX_NAME_CHARS)
        .collect();
    let cleaned = cleaned.trim();
    if cleaned.is_empty() {
        "attachment".to_owned()
    } else {
        cleaned.to_owned()
    }
}

fn calls(index: usize, made: Vec<CallBody>, limits: Limits) -> Result<Vec<ToolCall>, GatewayError> {
    if made.len() > limits.tools {
        return Err(invalid(format!(
            "messages[{index}] holds {} tool calls; the gateway accepts at most {} in one message.",
            made.len(),
            limits.tools
        )));
    }
    made.into_iter()
        .map(|call| {
            if let Some(kind) = call.kind.as_deref().filter(|kind| *kind != "function") {
                return Err(invalid(format!(
                    "messages[{index}] has a tool call of type {kind:?}; the gateway accepts function calls only."
                )));
            }
            let id = call
                .id
                .filter(|id| !id.trim().is_empty())
                .ok_or_else(|| {
                    invalid(format!(
                        "messages[{index}] has a tool call without an id; send back the id the model gave it."
                    ))
                })?;
            let name = Some(call.function.name)
                .filter(|name| !name.trim().is_empty())
                .ok_or_else(|| {
                    invalid(format!(
                        "messages[{index}] has a tool call without a function name."
                    ))
                })?;
            let arguments = match call.function.arguments {
                None | Some(Value::Null) => NO_ARGUMENTS.to_owned(),
                Some(Value::String(text)) if text.trim().is_empty() => NO_ARGUMENTS.to_owned(),
                Some(Value::String(text)) => text,
                Some(other) => other.to_string(),
            };
            Ok(ToolCall {
                id,
                name,
                arguments,
            })
        })
        .collect()
}
