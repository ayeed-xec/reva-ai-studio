use serde::{Deserialize, Serialize};
use serde_json::Value;
use studio_ports::inference::{
    ChatMessage, ChatRequest, CompletionRequest, Embedding, EmbeddingRequest, Embeddings, Role,
    Thinking, Usage,
};

const DETAIL_LIMIT: usize = 300;

#[derive(Debug, Serialize)]
pub(super) struct ChatBody<'a> {
    model: &'a str,
    messages: Vec<MessageBody<'a>>,
    max_tokens: u32,
    stream: bool,
    stream_options: StreamOptions,
    #[serde(skip_serializing_if = "Option::is_none")]
    chat_template_kwargs: Option<TemplateKwargs>,
}

#[derive(Debug, Serialize)]
struct TemplateKwargs {
    enable_thinking: bool,
}

#[derive(Debug, Serialize)]
struct MessageBody<'a> {
    role: &'static str,
    content: Content<'a>,
}

#[derive(Debug, Serialize)]
#[serde(untagged)]
enum Content<'a> {
    Text(&'a str),
    Parts(Vec<Part<'a>>),
}

#[derive(Debug, Serialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Part<'a> {
    Text { text: &'a str },
    ImageUrl { image_url: ImageUrl<'a> },
}

#[derive(Debug, Serialize)]
struct ImageUrl<'a> {
    url: &'a str,
}

fn content_of(message: &ChatMessage) -> Content<'_> {
    if message.images.is_empty() {
        return Content::Text(&message.content);
    }
    Content::Parts(
        std::iter::once(Part::Text {
            text: &message.content,
        })
        .chain(message.images.iter().map(|url| Part::ImageUrl {
            image_url: ImageUrl { url },
        }))
        .collect(),
    )
}

#[derive(Debug, Serialize)]
struct StreamOptions {
    include_usage: bool,
}

const WITH_USAGE: StreamOptions = StreamOptions {
    include_usage: true,
};

impl<'a> From<&'a ChatRequest> for ChatBody<'a> {
    fn from(request: &'a ChatRequest) -> Self {
        Self {
            model: request.model.as_str(),
            messages: request
                .messages
                .iter()
                .map(|message| MessageBody {
                    role: role_name(message.role),
                    content: content_of(message),
                })
                .collect(),
            max_tokens: request.max_tokens.get(),
            stream: true,
            stream_options: WITH_USAGE,
            chat_template_kwargs: match request.thinking {
                Thinking::ModelDefault => None,
                Thinking::Off => Some(TemplateKwargs {
                    enable_thinking: false,
                }),
            },
        }
    }
}

fn role_name(role: Role) -> &'static str {
    match role {
        Role::System => "system",
        Role::User => "user",
        Role::Assistant => "assistant",
    }
}

#[derive(Debug, Serialize)]
pub(super) struct CompletionBody<'a> {
    model: &'a str,
    prompt: &'a str,
    max_tokens: u32,
    stream: bool,
    stream_options: StreamOptions,
}

impl<'a> From<&'a CompletionRequest> for CompletionBody<'a> {
    fn from(request: &'a CompletionRequest) -> Self {
        Self {
            model: request.model.as_str(),
            prompt: &request.prompt,
            max_tokens: request.max_tokens.get(),
            stream: true,
            stream_options: WITH_USAGE,
        }
    }
}

#[derive(Debug, Serialize)]
pub(super) struct EmbeddingBody<'a> {
    model: &'a str,
    input: &'a [String],
    encoding_format: &'static str,
}

impl<'a> From<&'a EmbeddingRequest> for EmbeddingBody<'a> {
    fn from(request: &'a EmbeddingRequest) -> Self {
        Self {
            model: request.model.as_str(),
            input: &request.inputs,
            encoding_format: "float",
        }
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct ModelList {
    pub(super) data: Vec<ModelCard>,
}

#[derive(Debug, Deserialize)]
pub(super) struct ModelCard {
    pub(super) id: String,
    #[serde(default)]
    pub(super) root: Option<String>,
    #[serde(default)]
    pub(super) max_model_len: Option<u32>,
}

#[derive(Debug, Deserialize)]
pub(super) struct EmbeddingList {
    data: Vec<EmbeddingItem>,
    usage: Option<UsageBody>,
}

impl EmbeddingList {
    pub(super) fn into_ordered(self, inputs: usize) -> Option<Embeddings> {
        if self.data.len() != inputs {
            return None;
        }
        let mut slots = vec![None; inputs];
        for item in self.data {
            *slots.get_mut(item.index)? = Some(Embedding {
                values: item.embedding,
            });
        }
        Some(Embeddings {
            vectors: slots.into_iter().collect::<Option<_>>()?,
            prompt_tokens: self.usage.map(|usage| usage.prompt_tokens),
        })
    }
}

#[derive(Debug, Deserialize)]
struct EmbeddingItem {
    index: usize,
    embedding: Vec<f32>,
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub(super) enum Frame {
    Failure(ErrorBody),
    Chunk(Chunk),
}

#[derive(Debug, Deserialize)]
pub(super) struct Chunk {
    #[serde(default)]
    pub(super) choices: Vec<Choice>,
    pub(super) usage: Option<UsageBody>,
}

#[derive(Debug, Deserialize)]
pub(super) struct Choice {
    delta: Option<Delta>,
    text: Option<String>,
    pub(super) finish_reason: Option<String>,
}

impl Choice {
    pub(super) fn take_text(&mut self) -> Option<String> {
        self.delta
            .take()
            .and_then(|delta| delta.content)
            .or_else(|| self.text.take())
            .filter(|text| !text.is_empty())
    }
}

#[derive(Debug, Deserialize)]
struct Delta {
    content: Option<String>,
}

#[derive(Debug, Clone, Copy, Deserialize)]
pub(super) struct UsageBody {
    prompt_tokens: u32,
    #[serde(default)]
    completion_tokens: u32,
}

impl From<UsageBody> for Usage {
    fn from(usage: UsageBody) -> Self {
        Self {
            prompt_tokens: usage.prompt_tokens,
            completion_tokens: usage.completion_tokens,
        }
    }
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub(super) enum ErrorBody {
    Nested { error: ErrorDetail },
    Flat { message: String },
    Framework { detail: Value },
}

#[derive(Debug, Deserialize)]
#[serde(untagged)]
pub(super) enum ErrorDetail {
    Text(String),
    Described { message: String },
}

impl ErrorBody {
    pub(super) fn read(text: &str) -> Option<String> {
        serde_json::from_str::<Self>(text)
            .ok()
            .map(Self::into_message)
    }

    pub(super) fn into_message(self) -> String {
        let message = match self {
            Self::Nested {
                error: ErrorDetail::Text(message) | ErrorDetail::Described { message },
            }
            | Self::Flat { message }
            | Self::Framework {
                detail: Value::String(message),
            } => message,
            Self::Framework { detail } => detail.to_string(),
        };
        message.chars().take(DETAIL_LIMIT).collect()
    }
}

#[cfg(test)]
mod tests {
    use studio_ports::inference::ModelId;

    use super::*;

    #[test]
    fn a_studio_chat_request_goes_out_with_thinking_off_and_its_answer_limit()
    -> Result<(), Box<dyn std::error::Error>> {
        let request = |thinking| -> Result<ChatRequest, Box<dyn std::error::Error>> {
            Ok(ChatRequest {
                model: ModelId::new("student-chat")?,
                messages: vec![ChatMessage {
                    role: Role::User,
                    content: "What is a tensor?".to_owned(),
                    images: Vec::new(),
                }],
                max_tokens: 4096.try_into()?,
                thinking,
            })
        };

        let studio = serde_json::to_value(ChatBody::from(&request(Thinking::Off)?))?;
        let api = serde_json::to_value(ChatBody::from(&request(Thinking::ModelDefault)?))?;

        assert_eq!(studio["max_tokens"], 4096);
        assert_eq!(
            studio["chat_template_kwargs"],
            serde_json::json!({ "enable_thinking": false })
        );
        assert_eq!(api.get("chat_template_kwargs"), None);
        Ok(())
    }

    #[test]
    fn reads_the_error_shapes_of_the_engine_the_router_and_the_framework() {
        let shapes = [
            r#"{"object":"error","message":"The model `m` does not exist.","type":"NotFoundError","code":404}"#,
            r#"{"error":{"message":"The model `m` does not exist.","type":"NotFoundError","code":404}}"#,
            r#"{"error":"The model `m` does not exist."}"#,
            r#"{"detail":"The model `m` does not exist."}"#,
        ];

        for shape in shapes {
            assert_eq!(
                ErrorBody::read(shape).as_deref(),
                Some("The model `m` does not exist."),
                "{shape}"
            );
        }
    }

    #[test]
    fn orders_embeddings_by_index_and_refuses_a_missing_one() -> serde_json::Result<()> {
        let list = |json: &str| serde_json::from_str::<EmbeddingList>(json);
        let shuffled = list(
            r#"{"data":[{"index":1,"embedding":[0.5]},{"index":0,"embedding":[0.25]}],"usage":{"prompt_tokens":7,"total_tokens":7}}"#,
        )?;
        let gapped =
            list(r#"{"data":[{"index":0,"embedding":[0.5]},{"index":2,"embedding":[0.25]}]}"#)?;

        assert_eq!(
            shuffled.into_ordered(2),
            Some(Embeddings {
                vectors: vec![
                    Embedding { values: vec![0.25] },
                    Embedding { values: vec![0.5] }
                ],
                prompt_tokens: Some(7),
            })
        );
        assert_eq!(gapped.into_ordered(2), None);
        Ok(())
    }

    #[test]
    fn tells_a_stream_chunk_from_an_error_sent_inside_the_stream() -> serde_json::Result<()> {
        let chunk: Frame = serde_json::from_str(
            r#"{"id":"c","object":"chat.completion.chunk","choices":[{"index":0,"delta":{"content":"Hi"},"finish_reason":null}],"usage":null}"#,
        )?;
        let failure: Frame = serde_json::from_str(
            r#"{"error":{"object":"error","message":"engine stopped","type":"InternalServerError","code":500}}"#,
        )?;

        assert!(matches!(chunk, Frame::Chunk(_)));
        assert!(matches!(failure, Frame::Failure(_)));
        Ok(())
    }

    #[test]
    fn takes_text_from_chat_deltas_and_completion_choices_but_not_empty_role_deltas()
    -> serde_json::Result<()> {
        let text = |json: &str| -> serde_json::Result<Option<String>> {
            Ok(serde_json::from_str::<Choice>(json)?.take_text())
        };

        assert_eq!(
            text(r#"{"delta":{"content":"Hi"}}"#)?.as_deref(),
            Some("Hi")
        );
        assert_eq!(text(r#"{"text":" there"}"#)?.as_deref(), Some(" there"));
        assert_eq!(
            text(r#"{"delta":{"role":"assistant","content":""}}"#)?,
            None
        );
        Ok(())
    }
}
