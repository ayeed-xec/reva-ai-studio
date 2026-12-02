use serde_json::{Value, json};

const CREATED: u64 = 1_764_662_400;

#[derive(Debug, Clone, Copy)]
pub enum Shape {
    Chat,
    Completion,
}

#[derive(Debug, Clone)]
pub struct Frames {
    shape: Shape,
    model: String,
}

impl Frames {
    pub fn new(shape: Shape, model: &str) -> Self {
        Self {
            shape,
            model: model.to_owned(),
        }
    }

    pub fn opening(&self) -> Vec<Vec<u8>> {
        match self.shape {
            Shape::Chat => vec![self.chunk(&json!([{
                "index": 0,
                "delta": { "role": "assistant", "content": "" },
                "logprobs": null,
                "finish_reason": null
            }]))],
            Shape::Completion => Vec::new(),
        }
    }

    pub fn token(&self, text: &str) -> Vec<u8> {
        self.chunk(&json!([self.choice(text, None)]))
    }

    pub fn closing(
        &self,
        reason: &str,
        prompt_tokens: u32,
        completion_tokens: u32,
    ) -> Vec<Vec<u8>> {
        let usage = json!({
            "id": self.id(),
            "object": self.object(),
            "created": CREATED,
            "model": self.model,
            "choices": [],
            "usage": {
                "prompt_tokens": prompt_tokens,
                "completion_tokens": completion_tokens,
                "total_tokens": prompt_tokens + completion_tokens
            }
        });
        vec![
            self.chunk(&json!([self.choice("", Some(reason))])),
            event(&usage),
            b"data: [DONE]\n\n".to_vec(),
        ]
    }

    fn choice(&self, text: &str, finish_reason: Option<&str>) -> Value {
        match self.shape {
            Shape::Chat => json!({
                "index": 0,
                "delta": { "content": text },
                "logprobs": null,
                "finish_reason": finish_reason
            }),
            Shape::Completion => json!({
                "index": 0,
                "text": text,
                "logprobs": null,
                "finish_reason": finish_reason,
                "stop_reason": null
            }),
        }
    }

    fn chunk(&self, choices: &Value) -> Vec<u8> {
        event(&json!({
            "id": self.id(),
            "object": self.object(),
            "created": CREATED,
            "model": self.model,
            "choices": choices,
            "usage": null
        }))
    }

    fn id(&self) -> &'static str {
        match self.shape {
            Shape::Chat => "chatcmpl-fixture",
            Shape::Completion => "cmpl-fixture",
        }
    }

    fn object(&self) -> &'static str {
        match self.shape {
            Shape::Chat => "chat.completion.chunk",
            Shape::Completion => "text_completion",
        }
    }
}

fn event(value: &Value) -> Vec<u8> {
    format!("data: {value}\n\n").into_bytes()
}
