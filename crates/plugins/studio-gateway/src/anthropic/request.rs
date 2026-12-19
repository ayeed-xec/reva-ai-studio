use serde::Deserialize;
use serde_json::Value;
use serde_json::value::RawValue;
use studio_ports::inference::{
    ChatMessage, Role, Thinking, ToolCall, ToolChatMessage, ToolChoice, ToolDefinition,
};

use crate::error::GatewayError;
use crate::openai::request::{
    Counted, checked_tools, conversation_length, image_data, invalid, model_of, named_tool,
    null_as_default, read_file, requested, schema_size, too_many_images,
};
use crate::sampling::Asked;
use crate::service::Question;
use crate::tools::{Limits, Shaping, ToolUse};

const PART_SEPARATOR: &str = "\n";
const NO_ARGUMENTS: &str = "{}";

#[derive(Deserialize)]
pub struct MessagesBody {
    model: String,
    messages: Vec<MessageBody>,
    #[serde(default)]
    max_tokens: Option<u32>,
    #[serde(default)]
    system: Option<ContentBody>,
    #[serde(default, deserialize_with = "null_as_default")]
    stream: bool,
    #[serde(default)]
    tools: Option<Vec<ToolBody>>,
    #[serde(default)]
    tool_choice: Option<ChoiceBody>,
    #[serde(default)]
    temperature: Option<f64>,
    #[serde(default)]
    top_p: Option<f64>,
    #[serde(default)]
    top_k: Option<i64>,
    #[serde(default)]
    stop_sequences: Option<Vec<String>>,
    #[serde(default)]
    thinking: Option<ThinkingBody>,
    #[serde(default)]
    mcp_servers: Option<Vec<Value>>,
}

#[derive(Deserialize)]
struct MessageBody {
    role: String,
    content: ContentBody,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum ContentBody {
    Text(String),
    Blocks(Vec<Block>),
}

#[derive(Deserialize)]
struct Block {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    text: Option<String>,
    #[serde(default)]
    source: Option<SourceBody>,
    #[serde(default)]
    title: Option<String>,
    #[serde(default)]
    id: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    input: Option<Value>,
    #[serde(default)]
    tool_use_id: Option<String>,
    #[serde(default)]
    content: Option<ContentBody>,
    #[serde(default, deserialize_with = "null_as_default")]
    is_error: bool,
}

#[derive(Deserialize)]
struct SourceBody {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    media_type: Option<String>,
    #[serde(default)]
    data: Option<String>,
    #[serde(default)]
    content: Option<ContentBody>,
}

#[derive(Deserialize)]
struct ToolBody {
    #[serde(rename = "type", default)]
    kind: Option<String>,
    name: String,
    #[serde(default)]
    description: Option<String>,
    #[serde(default)]
    input_schema: Option<Box<RawValue>>,
}

#[derive(Deserialize)]
struct ChoiceBody {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default, deserialize_with = "null_as_default")]
    disable_parallel_tool_use: bool,
}

#[derive(Deserialize)]
struct ThinkingBody {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    budget_tokens: Option<u32>,
}

pub async fn question(
    body: MessagesBody,
    limits: Limits,
) -> Result<(Question, bool), GatewayError> {
    let model = model_of(body.model)?;
    conversation_length(body.messages.len(), limits)?;
    if body.mcp_servers.is_some_and(|servers| !servers.is_empty()) {
        return Err(invalid(
            "mcp_servers is not supported; connect MCP servers in your own client, which then offers their tools in tools.".to_owned(),
        ));
    }
    let (thinking, thinking_budget) = thinking(body.thinking)?;
    let sampling = Asked {
        temperature: body.temperature,
        top_p: body.top_p,
        top_k: body.top_k,
        stop: body.stop_sequences.unwrap_or_default(),
        seed: None,
        response_format: None,
        thinking_budget,
    }
    .checked("stop_sequences")?;
    let tools = tools(body.tools.unwrap_or_default(), limits)?;
    let (choice, parallel) = choice(body.tool_choice, &tools)?;
    let mut counted = Counted::default();
    let mut messages = Vec::with_capacity(body.messages.len().saturating_add(1));
    if let Some(system) = body.system {
        let text = plain_text("system", system)?;
        if !text.is_empty() {
            messages.push(said(Role::System, text, Vec::new()));
        }
    }
    for (index, message) in body.messages.into_iter().enumerate() {
        match message.role.as_str() {
            "user" => {
                user_turn(index, message.content, limits, &mut counted, &mut messages).await?;
            }
            "assistant" => messages.push(assistant_turn(index, message.content, limits)?),
            role => {
                return Err(invalid(format!(
                    "messages[{index}] has the role {role:?}; use \"user\" or \"assistant\", and put instructions in system."
                )));
            }
        }
    }
    conversation_length(messages.len(), limits)?;
    Ok((
        Question {
            model,
            messages,
            requested: requested(body.max_tokens)?,
            tools: ToolUse {
                tools,
                choice,
                parallel,
            },
            shaping: Shaping {
                thinking,
                sampling,
                completion: false,
            },
            attachments: counted.images + counted.files > 0,
        },
        body.stream,
    ))
}

fn said(role: Role, content: String, images: Vec<String>) -> ToolChatMessage {
    ToolChatMessage::Text(ChatMessage {
        role,
        content,
        images,
    })
}

fn thinking(asked: Option<ThinkingBody>) -> Result<(Thinking, Option<u32>), GatewayError> {
    let Some(asked) = asked else {
        return Ok((Thinking::Off, None));
    };
    match asked.kind.as_str() {
        "enabled" => Ok((Thinking::On, asked.budget_tokens)),
        "adaptive" => Ok((Thinking::On, None)),
        "disabled" => Ok((Thinking::Off, None)),
        other => Err(invalid(format!(
            "thinking has the type {other:?}; use \"enabled\" with budget_tokens, or \"disabled\"."
        ))),
    }
}

fn tools(offered: Vec<ToolBody>, limits: Limits) -> Result<Vec<ToolDefinition>, GatewayError> {
    checked_tools(offered.len(), limits)?;
    let tools: Vec<ToolDefinition> = offered
        .into_iter()
        .enumerate()
        .map(|(index, tool)| {
            if let Some(kind) = tool.kind.as_deref().filter(|kind| *kind != "custom") {
                return Err(invalid(format!(
                    "tools[{index}] is the server tool {kind:?}, which this gateway does not run. Offer only tools your client runs, each with a name, a description and an input_schema."
                )));
            }
            if tool
                .input_schema
                .as_deref()
                .is_some_and(|schema| !schema.get().trim_start().starts_with('{'))
            {
                return Err(invalid(format!(
                    "The input_schema of tool {:?} must be a JSON schema object.",
                    tool.name
                )));
            }
            named_tool(index, &tool.name, tool.description, tool.input_schema, None)
        })
        .collect::<Result<_, _>>()?;
    schema_size(&tools, limits)?;
    Ok(tools)
}

fn choice(
    asked: Option<ChoiceBody>,
    tools: &[ToolDefinition],
) -> Result<(Option<ToolChoice>, Option<bool>), GatewayError> {
    let Some(asked) = asked else {
        return Ok((None, None));
    };
    let parallel = asked.disable_parallel_tool_use.then_some(false);
    let choice = match asked.kind.as_str() {
        "auto" => ToolChoice::Auto,
        "none" => ToolChoice::None,
        "any" if tools.is_empty() => {
            return Err(invalid(
                "tool_choice is \"any\" but the request offers no tools.".to_owned(),
            ));
        }
        "any" => ToolChoice::Required,
        "tool" => {
            let name = asked.name.ok_or_else(|| {
                invalid("tool_choice of type \"tool\" needs the name of the tool.".to_owned())
            })?;
            if !tools.iter().any(|tool| tool.name == name) {
                return Err(invalid(format!(
                    "tool_choice names the tool {name:?}, which is not among the tools of this request."
                )));
            }
            ToolChoice::Function(name)
        }
        other => {
            return Err(invalid(format!(
                "tool_choice has the type {other:?}; use \"auto\", \"any\", \"tool\" or \"none\"."
            )));
        }
    };
    Ok((Some(choice), parallel))
}

fn plain_text(field: &str, content: ContentBody) -> Result<String, GatewayError> {
    match content {
        ContentBody::Text(text) => Ok(text),
        ContentBody::Blocks(blocks) => blocks
            .into_iter()
            .map(|block| match (block.kind.as_str(), block.text) {
                ("text", Some(text)) => Ok(text),
                (kind, _) => Err(invalid(format!(
                    "{field} holds a {kind:?} block; only text blocks are read there."
                ))),
            })
            .collect::<Result<Vec<_>, _>>()
            .map(|texts| texts.join(PART_SEPARATOR)),
    }
}

fn text_of(index: usize, block: Block) -> Result<String, GatewayError> {
    block
        .text
        .ok_or_else(|| invalid(format!("messages[{index}] has a text block without text.")))
}

async fn user_turn(
    index: usize,
    content: ContentBody,
    limits: Limits,
    counted: &mut Counted,
    messages: &mut Vec<ToolChatMessage>,
) -> Result<(), GatewayError> {
    let blocks = match content {
        ContentBody::Text(text) => {
            messages.push(said(Role::User, text, Vec::new()));
            return Ok(());
        }
        ContentBody::Blocks(blocks) => blocks,
    };
    let mut texts = Vec::new();
    let mut images = Vec::new();
    for block in blocks {
        match block.kind.as_str() {
            "text" => texts.push(text_of(index, block)?),
            "image" => images.push(image(index, block.source, limits, counted)?),
            "document" => texts.push(document(index, block, limits, counted).await?),
            "tool_result" => {
                messages.push(tool_result(index, block, limits, counted, &mut images).await?);
            }
            "thinking" | "redacted_thinking" => {}
            kind => return Err(unknown_block(index, kind)),
        }
    }
    if !texts.is_empty() || !images.is_empty() {
        messages.push(said(Role::User, texts.join(PART_SEPARATOR), images));
    }
    Ok(())
}

fn unknown_block(index: usize, kind: &str) -> GatewayError {
    invalid(format!(
        "messages[{index}] has a {kind:?} block, which the gateway does not accept. Send text, image, document, tool_use and tool_result blocks."
    ))
}

async fn tool_result(
    index: usize,
    block: Block,
    limits: Limits,
    counted: &mut Counted,
    images: &mut Vec<String>,
) -> Result<ToolChatMessage, GatewayError> {
    let call_id = block
        .tool_use_id
        .filter(|id| !id.trim().is_empty())
        .ok_or_else(|| {
            invalid(format!(
                "messages[{index}] has a tool_result without a tool_use_id; give the id of the tool_use it answers."
            ))
        })?;
    let mut texts = Vec::new();
    match block.content {
        None => {}
        Some(ContentBody::Text(text)) => texts.push(text),
        Some(ContentBody::Blocks(inner)) => {
            for part in inner {
                match part.kind.as_str() {
                    "text" => texts.push(text_of(index, part)?),
                    "image" => images.push(image(index, part.source, limits, counted)?),
                    "document" => texts.push(document(index, part, limits, counted).await?),
                    kind => return Err(unknown_block(index, kind)),
                }
            }
        }
    }
    let content = texts.join(PART_SEPARATOR);
    Ok(ToolChatMessage::Result {
        call_id,
        content: if block.is_error {
            format!("Error: {content}")
        } else {
            content
        },
    })
}

fn base64_source(index: usize, source: SourceBody, what: &str) -> Result<String, GatewayError> {
    match source.kind.as_str() {
        "base64" => {
            let media = source.media_type.ok_or_else(|| {
                invalid(format!(
                    "messages[{index}] has a base64 {what} without a media_type."
                ))
            })?;
            let data = source.data.ok_or_else(|| {
                invalid(format!(
                    "messages[{index}] has a base64 {what} without data."
                ))
            })?;
            Ok(format!("data:{media};base64,{data}"))
        }
        "url" => Err(invalid(format!(
            "messages[{index}] gives a {what} by link; the gateway does not fetch links. Send the {what} itself as a base64 source."
        ))),
        "file" => Err(invalid(format!(
            "messages[{index}] names an uploaded file; the gateway keeps no uploaded files, so send the {what} itself as a base64 source."
        ))),
        kind => Err(invalid(format!(
            "messages[{index}] has a {what} source of type {kind:?}, which the gateway does not read."
        ))),
    }
}

fn image(
    index: usize,
    source: Option<SourceBody>,
    limits: Limits,
    counted: &mut Counted,
) -> Result<String, GatewayError> {
    counted.images += 1;
    if counted.images > limits.images {
        return Err(too_many_images(limits.images));
    }
    let source = source.ok_or_else(|| {
        invalid(format!(
            "messages[{index}] has an image block without a source."
        ))
    })?;
    image_data(index, base64_source(index, source, "image")?, limits)
}

async fn document(
    index: usize,
    block: Block,
    limits: Limits,
    counted: &mut Counted,
) -> Result<String, GatewayError> {
    counted.files += 1;
    let source = block.source.ok_or_else(|| {
        invalid(format!(
            "messages[{index}] has a document block without a source."
        ))
    })?;
    let titled = |text: String| match &block.title {
        Some(title) => format!("Document \"{title}\":\n{text}"),
        None => text,
    };
    match source.kind.as_str() {
        "text" => Ok(titled(source.data.unwrap_or_default())),
        "content" => Ok(titled(plain_text(
            &format!("messages[{index}] document"),
            source.content.unwrap_or(ContentBody::Blocks(Vec::new())),
        )?)),
        _ => {
            let data = base64_source(index, source, "document")?;
            read_file(index, block.title.as_deref(), &data, limits).await
        }
    }
}

fn assistant_turn(
    index: usize,
    content: ContentBody,
    limits: Limits,
) -> Result<ToolChatMessage, GatewayError> {
    let blocks = match content {
        ContentBody::Text(text) => return Ok(said(Role::Assistant, text, Vec::new())),
        ContentBody::Blocks(blocks) => blocks,
    };
    let mut texts = Vec::new();
    let mut calls = Vec::new();
    for block in blocks {
        match block.kind.as_str() {
            "text" => texts.push(text_of(index, block)?),
            "tool_use" => calls.push(call(index, block)?),
            "thinking" | "redacted_thinking" => {}
            "image" | "document" => {
                return Err(invalid(format!(
                    "messages[{index}] has a {} block; only user messages may carry images and documents.",
                    block.kind
                )));
            }
            kind => return Err(unknown_block(index, kind)),
        }
    }
    if calls.len() > limits.tools {
        return Err(invalid(format!(
            "messages[{index}] holds {} tool calls; the gateway accepts at most {} in one message.",
            calls.len(),
            limits.tools
        )));
    }
    let content = texts.join(PART_SEPARATOR);
    if calls.is_empty() {
        Ok(said(Role::Assistant, content, Vec::new()))
    } else {
        Ok(ToolChatMessage::Calls { content, calls })
    }
}

fn call(index: usize, block: Block) -> Result<ToolCall, GatewayError> {
    let id = block.id.filter(|id| !id.trim().is_empty()).ok_or_else(|| {
        invalid(format!(
            "messages[{index}] has a tool_use without an id; send back the id the model gave it."
        ))
    })?;
    let name = block
        .name
        .filter(|name| !name.trim().is_empty())
        .ok_or_else(|| invalid(format!("messages[{index}] has a tool_use without a name.")))?;
    let arguments = match block.input {
        None | Some(Value::Null) => NO_ARGUMENTS.to_owned(),
        Some(input) => input.to_string(),
    };
    Ok(ToolCall {
        id,
        name,
        arguments,
    })
}
