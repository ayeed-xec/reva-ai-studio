use std::num::NonZeroU32;

use serde::{Deserialize, Deserializer};
use serde_json::Value;
use serde_json::value::RawValue;
use studio_ports::inference::{
    ChatMessage, ModelId, Role, ToolCall, ToolChatMessage, ToolChoice, ToolDefinition,
};

use crate::error::GatewayError;
use crate::service::Question;
use crate::tools::{
    MAX_MESSAGES, MAX_TOOL_CALLS_IN_A_MESSAGE, MAX_TOOL_NAME_CHARS, MAX_TOOL_SCHEMA_BYTES,
    MAX_TOOLS, ToolUse, schema_bytes,
};

const PART_SEPARATOR: &str = "\n";
const NO_ARGUMENTS: &str = "{}";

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

fn null_as_default<'de, D, T>(deserializer: D) -> Result<T, D::Error>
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

fn invalid(message: String) -> GatewayError {
    GatewayError::InvalidRequest(message)
}

pub fn question(body: ChatCompletionBody) -> Result<(Question, Shape), GatewayError> {
    let model = ModelId::new(body.model).map_err(|error| invalid(format!("{error}.")))?;
    if body.messages.is_empty() {
        return Err(invalid(
            "The conversation has no messages. Send at least one user message.".to_owned(),
        ));
    }
    if body.messages.len() > MAX_MESSAGES {
        return Err(invalid(format!(
            "The conversation has {} messages; the gateway accepts at most {MAX_MESSAGES} in one request. Summarise the earlier turns or start a new conversation.",
            body.messages.len()
        )));
    }
    let requested = match body.max_completion_tokens.or(body.max_tokens) {
        None => None,
        Some(limit) => Some(NonZeroU32::new(limit).ok_or_else(|| {
            invalid(
                "max_tokens must be at least 1; leave it out to get this lab's full allowance."
                    .to_owned(),
            )
        })?),
    };
    let tools = tools(body.tools.unwrap_or_default())?;
    let choice = choice(body.tool_choice, &tools)?;
    let messages = body
        .messages
        .into_iter()
        .enumerate()
        .map(|(index, message)| turn(index, message))
        .collect::<Result<_, _>>()?;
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
        },
        Shape {
            stream: body.stream,
            usage_chunk: body
                .stream_options
                .is_some_and(|options| options.include_usage),
        },
    ))
}

fn tools(offered: Vec<ToolBody>) -> Result<Vec<ToolDefinition>, GatewayError> {
    if offered.len() > MAX_TOOLS {
        return Err(invalid(format!(
            "The request offers {} tools; the gateway accepts at most {MAX_TOOLS}. Send only the tools this conversation needs.",
            offered.len()
        )));
    }
    let tools: Vec<ToolDefinition> = offered
        .into_iter()
        .enumerate()
        .map(|(index, tool)| definition(index, tool))
        .collect::<Result<_, _>>()?;
    let bytes = tools
        .iter()
        .map(schema_bytes)
        .fold(0, usize::saturating_add);
    if bytes > MAX_TOOL_SCHEMA_BYTES {
        return Err(invalid(format!(
            "The tool definitions are {bytes} bytes together; the gateway accepts at most {MAX_TOOL_SCHEMA_BYTES}. Send fewer tools or shorten their descriptions and schemas."
        )));
    }
    Ok(tools)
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
    let name = tool_name(&function.name)
        .ok_or_else(|| {
            invalid(format!(
                "tools[{index}] needs a function name of 1 to {MAX_TOOL_NAME_CHARS} characters."
            ))
        })?
        .to_owned();
    let parameters = function.parameters.map(|schema| schema.get().to_owned());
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
        description: function.description,
        parameters,
        strict: function.strict,
    })
}

fn tool_name(name: &str) -> Option<&str> {
    let name = name.trim();
    (!name.is_empty() && name.chars().count() <= MAX_TOOL_NAME_CHARS).then_some(name)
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

fn turn(index: usize, message: MessageBody) -> Result<ToolChatMessage, GatewayError> {
    let content = message
        .content
        .map(|content| text(index, content))
        .transpose()?;
    let said = |role: Role, content: Option<String>| {
        content
            .map(|content| {
                ToolChatMessage::Text(ChatMessage {
                    role,
                    content,
                    images: Vec::new(),
                })
            })
            .ok_or_else(|| invalid(format!("messages[{index}] has no content.")))
    };
    match message.role {
        Speaker::System | Speaker::Developer => said(Role::System, content),
        Speaker::User => said(Role::User, content),
        Speaker::Assistant => {
            let calls = calls(index, message.tool_calls.unwrap_or_default())?;
            let content = content.unwrap_or_default();
            if calls.is_empty() {
                said(Role::Assistant, Some(content))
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
                content: content.unwrap_or_default(),
            })
        }
    }
}

fn text(index: usize, content: ContentBody) -> Result<String, GatewayError> {
    let parts = match content {
        ContentBody::Text(text) => return Ok(text),
        ContentBody::Parts(parts) => parts,
    };
    let mut texts = Vec::with_capacity(parts.len());
    for part in parts {
        match (part.kind.as_str(), part.text) {
            ("text" | "input_text" | "output_text", Some(text)) => texts.push(text),
            ("text" | "input_text" | "output_text", None) => {
                return Err(invalid(format!(
                    "messages[{index}] has a text part without text."
                )));
            }
            (kind, _) => {
                return Err(invalid(format!(
                    "messages[{index}] has a content part of type {kind:?}; this endpoint reads text only. Send the text parts and leave images, audio and files out."
                )));
            }
        }
    }
    Ok(texts.join(PART_SEPARATOR))
}

fn calls(index: usize, made: Vec<CallBody>) -> Result<Vec<ToolCall>, GatewayError> {
    if made.len() > MAX_TOOL_CALLS_IN_A_MESSAGE {
        return Err(invalid(format!(
            "messages[{index}] holds {} tool calls; the gateway accepts at most {MAX_TOOL_CALLS_IN_A_MESSAGE} in one message.",
            made.len()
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
            let name = tool_name(&call.function.name)
                .ok_or_else(|| {
                    invalid(format!(
                        "messages[{index}] has a tool call without a function name."
                    ))
                })?
                .to_owned();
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
