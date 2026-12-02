use serde_json::Value;

use crate::events::Event;

pub enum Progress {
    Token,
    Finished,
    Failed(String),
    Other,
}

pub fn chat(event: &Event) -> Progress {
    match event.name.as_deref() {
        Some("token") => Progress::Token,
        Some("done") => Progress::Finished,
        Some("error") => Progress::Failed(message_in(&event.data)),
        _ => Progress::Other,
    }
}

pub fn gateway(event: &Event) -> Progress {
    if event.data == "[DONE]" {
        return Progress::Finished;
    }
    let Ok(chunk) = serde_json::from_str::<Value>(&event.data) else {
        return Progress::Other;
    };
    if chunk.get("error").is_some() {
        return Progress::Failed(message_in(&event.data));
    }
    let content = chunk
        .pointer("/choices/0/delta/content")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if content.is_empty() {
        Progress::Other
    } else {
        Progress::Token
    }
}

fn message_in(data: &str) -> String {
    serde_json::from_str::<Value>(data)
        .ok()
        .and_then(|body| {
            ["/message", "/error/message"]
                .into_iter()
                .find_map(|pointer| {
                    body.pointer(pointer)
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                })
        })
        .unwrap_or_else(|| data.to_owned())
}

#[cfg(test)]
mod tests {
    use super::{Progress, chat, gateway};
    use crate::events::Event;

    fn unnamed(data: &str) -> Event {
        Event {
            name: None,
            data: data.to_owned(),
        }
    }

    #[test]
    fn reads_the_message_of_a_chat_error_event() {
        let event = Event {
            name: Some("error".to_owned()),
            data: r#"{"message":"the model stopped answering"}"#.to_owned(),
        };

        assert!(matches!(
            chat(&event),
            Progress::Failed(message) if message == "the model stopped answering"
        ));
    }

    #[test]
    fn counts_only_gateway_chunks_that_carry_text_as_tokens() {
        let role_only = unnamed(r#"{"choices":[{"delta":{"role":"assistant"}}]}"#);
        let text = unnamed(r#"{"choices":[{"delta":{"content":"A"}}]}"#);

        assert!(matches!(gateway(&role_only), Progress::Other));
        assert!(matches!(gateway(&text), Progress::Token));
        assert!(matches!(gateway(&unnamed("[DONE]")), Progress::Finished));
    }

    #[test]
    fn reads_the_message_of_a_gateway_error_chunk() {
        let event = unnamed(r#"{"error":{"message":"lab cap reached"}}"#);

        assert!(matches!(
            gateway(&event),
            Progress::Failed(message) if message == "lab cap reached"
        ));
    }
}
