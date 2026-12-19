use std::num::NonZeroU32;

use futures::StreamExt;
use studio_plugin::{PluginState, PolicyField, UserId};
use studio_ports::inference::{
    ChatMessage, ChatRequest, CompletionRequest, InferenceBackend, ModelId, Role, Sampling,
    Thinking, Tier, ToolCall, ToolChatMessage, ToolChatRequest, ToolChoice, ToolDefinition,
    ToolStreamEvent, ToolTokenStream,
};

use crate::domain::{Turn, estimated_tokens};
use crate::error::GatewayError;

pub const MAX_TOOLS: PolicyField = PolicyField::number(
    "gateway.max_tools",
    "Most tools in one API request",
    "A request to the model API that offers more function tools than this is refused. Coding tools send every tool, including those of their MCP servers, with every request.",
    (1, 2048),
    256,
    "tools",
);

pub const MAX_TOOL_SCHEMA_KIB: PolicyField = PolicyField::number(
    "gateway.max_tool_schema_kib",
    "Most tool definition text in one API request",
    "The names, descriptions and JSON schemas of all tools in one request to the model API may add up to this much. The prompt cap still applies to what they cost in tokens.",
    (64, 8192),
    1024,
    "KiB",
);

pub const MAX_MESSAGES: PolicyField = PolicyField::number(
    "gateway.max_messages",
    "Most messages in one API request",
    "A request to the model API with a longer conversation than this is refused. Each tool call and each tool result is one message.",
    (100, 20000),
    4096,
    "messages",
);

pub const MAX_IMAGES: PolicyField = PolicyField::number(
    "gateway.max_images",
    "Most images in one API request",
    "A request to the model API with more images than this, counted over all its messages, is refused. Zero turns image input off.",
    (0, 16),
    4,
    "images",
);

pub const MAX_IMAGE_MIB: PolicyField = PolicyField::number(
    "gateway.max_image_mib",
    "Largest image in an API request",
    "An image sent to the model API may be at most this large once decoded. The whole request is also capped at 16 MiB, base64 included.",
    (1, 12),
    10,
    "MiB",
);

pub const MAX_FILE_MIB: PolicyField = PolicyField::number(
    "gateway.max_file_mib",
    "Largest PDF or Word file in an API request",
    "A PDF or Word file sent to the model API may be at most this large once decoded. Its text is read on the server; at most 30 PDF pages and 24,000 characters per file reach the model.",
    (1, 12),
    10,
    "MiB",
);

pub const MAX_TOOL_NAME_CHARS: usize = 128;
pub const MAX_BODY_BYTES: usize = 16 * 1024 * 1024;
const BYTES_PER_KIB: usize = 1024;

#[derive(Clone, Copy, Debug)]
pub struct Limits {
    pub tools: usize,
    pub tool_schema_bytes: usize,
    pub messages: usize,
    pub images: usize,
    pub image_bytes: usize,
    pub file_bytes: usize,
}

impl Limits {
    pub fn of(state: &PluginState) -> Self {
        let policy = state.policy();
        let number = |field: &PolicyField| usize::try_from(policy.number(field)).unwrap_or(0);
        Self {
            tools: number(&MAX_TOOLS),
            tool_schema_bytes: number(&MAX_TOOL_SCHEMA_KIB).saturating_mul(BYTES_PER_KIB),
            messages: number(&MAX_MESSAGES),
            images: number(&MAX_IMAGES),
            image_bytes: number(&MAX_IMAGE_MIB).saturating_mul(BYTES_PER_KIB * BYTES_PER_KIB),
            file_bytes: number(&MAX_FILE_MIB).saturating_mul(BYTES_PER_KIB * BYTES_PER_KIB),
        }
    }
}

pub fn tool_name(name: &str) -> Option<&str> {
    let well_formed = !name.is_empty()
        && name.chars().count() <= MAX_TOOL_NAME_CHARS
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | '-' | '.'));
    well_formed.then_some(name)
}

#[derive(Debug, Default)]
pub struct ToolUse {
    pub tools: Vec<ToolDefinition>,
    pub choice: Option<ToolChoice>,
    pub parallel: Option<bool>,
}

impl ToolUse {
    pub fn estimated(&self) -> u32 {
        self.tools
            .iter()
            .map(|tool| {
                estimated_tokens(&tool.name)
                    .saturating_add(tool.description.as_deref().map_or(0, estimated_tokens))
                    .saturating_add(tool.parameters.as_deref().map_or(0, estimated_tokens))
            })
            .fold(0, u32::saturating_add)
    }
}

pub fn schema_bytes(tool: &ToolDefinition) -> usize {
    tool.name
        .len()
        .saturating_add(tool.description.as_deref().map_or(0, str::len))
        .saturating_add(tool.parameters.as_deref().map_or(0, str::len))
}

fn call_tokens(call: &ToolCall) -> u32 {
    estimated_tokens(&call.id)
        .saturating_add(estimated_tokens(&call.name))
        .saturating_add(estimated_tokens(&call.arguments))
}

impl Turn for ToolChatMessage {
    fn estimated(&self) -> u32 {
        match self {
            Self::Text(message) => message.estimated(),
            Self::Calls { content, calls } => calls
                .iter()
                .map(call_tokens)
                .fold(estimated_tokens(content), u32::saturating_add),
            Self::Result { call_id, content } => {
                estimated_tokens(call_id).saturating_add(estimated_tokens(content))
            }
        }
    }

    fn always_kept(&self) -> bool {
        matches!(self, Self::Text(message) if message.always_kept())
    }

    fn opens_an_exchange(&self) -> bool {
        matches!(self, Self::Text(message) if message.opens_an_exchange())
    }
}

fn offered(tools: &ToolUse) -> Option<serde_json::Value> {
    (!tools.tools.is_empty()).then(|| {
        serde_json::json!({
            "tools": tools.tools.iter().map(|tool| tool.name.as_str()).collect::<Vec<_>>(),
            "tool_choice": match &tools.choice {
                None => serde_json::Value::Null,
                Some(ToolChoice::None) => "none".into(),
                Some(ToolChoice::Auto) => "auto".into(),
                Some(ToolChoice::Required) => "required".into(),
                Some(ToolChoice::Function(name)) => serde_json::json!({ "function": name }),
            },
        })
    })
}

pub fn prompt(messages: &[ToolChatMessage], tools: &ToolUse) -> String {
    serde_json::Value::Array(
        offered(tools)
            .into_iter()
            .chain(messages.iter().map(|message| match message {
                ToolChatMessage::Text(message) => serde_json::json!({
                    "role": match message.role {
                        Role::System => "system",
                        Role::User => "user",
                        Role::Assistant => "assistant",
                    },
                    "content": message.content,
                }),
                ToolChatMessage::Calls { content, calls } => serde_json::json!({
                    "role": "assistant",
                    "content": content,
                    "tool_calls": calls
                        .iter()
                        .map(|call| serde_json::json!({
                            "id": call.id,
                            "name": call.name,
                            "arguments": call.arguments,
                        }))
                        .collect::<Vec<_>>(),
                }),
                ToolChatMessage::Result { call_id, content } => serde_json::json!({
                    "role": "tool",
                    "tool_call_id": call_id,
                    "content": content,
                }),
            }))
            .collect(),
    )
    .to_string()
}

pub enum Ask {
    Plain(ChatRequest),
    Tools(ToolChatRequest),
    Completion(CompletionRequest),
}

pub struct Shaping {
    pub thinking: Thinking,
    pub sampling: Sampling,
    pub completion: bool,
}

impl Ask {
    pub fn new(
        model: ModelId,
        messages: Vec<ToolChatMessage>,
        max_tokens: NonZeroU32,
        tools: ToolUse,
        uses_tools: bool,
        shaping: Shaping,
    ) -> Self {
        let Shaping {
            thinking,
            sampling,
            completion,
        } = shaping;
        if completion {
            return Self::Completion(CompletionRequest {
                model,
                prompt: messages
                    .into_iter()
                    .map(|message| message.content().to_owned())
                    .collect(),
                max_tokens,
                sampling,
                user: None,
            });
        }
        if uses_tools || thinking == Thinking::On || !sampling.is_default() {
            let offered = !tools.tools.is_empty();
            return Self::Tools(ToolChatRequest {
                model,
                messages,
                max_tokens,
                thinking,
                tool_choice: tools.choice.filter(|_| offered),
                parallel_tool_calls: tools.parallel.filter(|_| offered),
                tools: tools.tools,
                sampling,
                user: None,
            });
        }
        Self::Plain(ChatRequest {
            model,
            messages: messages.into_iter().filter_map(plain).collect(),
            max_tokens,
            thinking,
            user: None,
        })
    }

    pub fn model(&self) -> &ModelId {
        match self {
            Self::Plain(request) => &request.model,
            Self::Tools(request) => &request.model,
            Self::Completion(request) => &request.model,
        }
    }

    pub async fn send(
        self,
        engine: &dyn InferenceBackend,
        tier: Tier,
        user: UserId,
    ) -> Result<ToolTokenStream, GatewayError> {
        match self {
            Self::Plain(mut request) => {
                request.user = Some(user.as_uuid());
                Ok(engine
                    .chat(tier, request)
                    .await?
                    .map(|event| event.map(ToolStreamEvent::from))
                    .boxed())
            }
            Self::Tools(mut request) => {
                request.user = Some(user.as_uuid());
                Ok(engine.chat_with_tools(tier, request).await?)
            }
            Self::Completion(mut request) => {
                request.user = Some(user.as_uuid());
                Ok(engine
                    .complete(tier, request)
                    .await?
                    .map(|event| event.map(ToolStreamEvent::from))
                    .boxed())
            }
        }
    }
}

fn plain(message: ToolChatMessage) -> Option<ChatMessage> {
    match message {
        ToolChatMessage::Text(message) => Some(message),
        ToolChatMessage::Calls { .. } | ToolChatMessage::Result { .. } => None,
    }
}

pub fn uses_tools(messages: &[ToolChatMessage], tools: &ToolUse) -> bool {
    !tools.tools.is_empty()
        || messages
            .iter()
            .any(|message| !matches!(message, ToolChatMessage::Text(_)))
}
