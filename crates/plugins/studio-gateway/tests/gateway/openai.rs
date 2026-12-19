use std::sync::Arc;

use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_ports::fakes::ScriptedInference;
use studio_ports::inference::{InferenceError, Thinking};

use crate::support::{
    Failure, Lab, MODEL, Reply, TestResult, backend, lab, lab_with, question, student, words,
};

const COMPLETIONS: &str = "/api/gateway/v1/completions";

#[tokio::test]
async fn lists_the_chat_models_in_the_openai_shape() -> TestResult {
    let lab = lab(backend()?).await?;

    let reply = lab
        .call(&student(), Method::GET, "/api/gateway/v1/models", None)
        .await?;

    assert_eq!(reply.status, StatusCode::OK);
    let list = reply.json()?;
    assert_eq!(list["object"], "list");
    assert_eq!(list["data"][0]["id"], MODEL);
    assert_eq!(list["data"][0]["object"], "model");
    Ok(())
}

#[tokio::test]
async fn streams_an_answer_as_openai_chunks_ending_with_done() -> TestResult {
    let lab = lab(backend()?.with_reply(["A tensor", " is", " an array."])).await?;

    let reply = lab
        .ask(&student(), &question("What is a tensor?"), None)
        .await?;

    assert_eq!(reply.status, StatusCode::OK);
    assert_eq!(reply.header("x-accel-buffering"), Some("no"));
    let events = reply.events();
    assert_eq!(events.last().map(String::as_str), Some("[DONE]"));
    let chunks: Vec<Value> = events
        .iter()
        .filter(|event| *event != "[DONE]")
        .map(|event| serde_json::from_str(event))
        .collect::<Result<_, _>>()?;
    let text: String = chunks
        .iter()
        .filter_map(|chunk| chunk["choices"][0]["delta"]["content"].as_str())
        .collect();
    assert_eq!(text, "A tensor is an array.");
    assert_eq!(chunks[0]["object"], "chat.completion.chunk");
    assert_eq!(chunks[0]["choices"][0]["delta"]["role"], "assistant");
    let last = &chunks[chunks.len() - 1];
    assert_eq!(last["choices"][0]["finish_reason"], "stop");
    assert_eq!(last["usage"]["completion_tokens"], 3);
    Ok(())
}

#[tokio::test]
async fn answers_in_one_body_when_streaming_is_off() -> TestResult {
    let lab = lab(backend()?.with_reply(["Hello", " there."])).await?;
    let mut body = question("Hi");
    body["stream"] = json!(false);

    let reply = lab.ask(&student(), &body, None).await?;

    assert_eq!(reply.status, StatusCode::OK);
    let completion = reply.json()?;
    assert_eq!(completion["object"], "chat.completion");
    assert_eq!(
        completion["choices"][0]["message"]["content"],
        "Hello there."
    );
    assert_eq!(completion["choices"][0]["finish_reason"], "stop");
    assert_eq!(completion["usage"]["total_tokens"], 3);
    Ok(())
}

#[tokio::test]
async fn clamps_an_over_cap_max_tokens_instead_of_refusing_it() -> TestResult {
    let lab = lab(backend()?.with_reply(words(300))).await?;
    let mut body = question("Write a long essay.");
    body["max_tokens"] = json!(4096);
    body["stream"] = json!(false);

    let reply = lab.ask(&student(), &body, None).await?;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    assert_eq!(reply.header("x-studio-max-tokens"), Some("128"));
    let completion = reply.json()?;
    assert_eq!(completion["usage"]["completion_tokens"], 128);
    assert_eq!(completion["choices"][0]["finish_reason"], "length");
    Ok(())
}

#[tokio::test]
async fn keeps_a_smaller_max_tokens_as_asked() -> TestResult {
    let lab = lab(backend()?.with_reply(words(300))).await?;
    let mut body = question("Summarise in a few words.");
    body["max_tokens"] = json!(16);

    let reply = lab.ask(&student(), &body, None).await?;

    assert_eq!(reply.header("x-studio-max-tokens"), Some("16"));
    Ok(())
}

#[tokio::test]
async fn leaves_out_earlier_turns_when_the_conversation_is_over_the_prompt_cap() -> TestResult {
    let lab = lab(backend()?).await?;
    lab.configure(|settings| settings["playground_caps"]["prompt_tokens"] = json!(20))
        .await?;
    let long_turn = "x".repeat(60);
    let body = json!({
        "model": MODEL,
        "messages": [
            { "role": "system", "content": "Answer briefly." },
            { "role": "user", "content": long_turn },
            { "role": "assistant", "content": long_turn },
            { "role": "user", "content": "And now?" }
        ]
    });

    let reply = lab.ask(&student(), &body, None).await?;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    assert_eq!(reply.json()?["usage"]["prompt_tokens"], 4);
    Ok(())
}

#[tokio::test]
async fn refuses_a_single_message_over_the_prompt_cap_and_names_the_cap() -> TestResult {
    let lab = lab(backend()?).await?;
    lab.configure(|settings| settings["playground_caps"]["prompt_tokens"] = json!(20))
        .await?;

    let reply = lab
        .ask(&student(), &question(&"y".repeat(400)), None)
        .await?;

    assert_eq!(reply.status, StatusCode::BAD_REQUEST);
    let error = &reply.json()?["error"];
    assert_eq!(error["code"], "prompt_over_cap");
    assert!(
        error["message"]
            .as_str()
            .is_some_and(|message| message.contains("the 20 this lab accepts")),
        "{error}"
    );
    Ok(())
}

#[tokio::test]
async fn names_an_unknown_model_in_the_openai_error_shape() -> TestResult {
    let lab = lab(backend()?).await?;
    let mut body = question("Hi");
    body["model"] = json!("retired-model");

    let reply = lab.ask(&student(), &body, None).await?;

    assert_eq!(reply.status, StatusCode::NOT_FOUND);
    let error = &reply.json()?["error"];
    assert_eq!(error["code"], "model_not_found");
    assert_eq!(error["type"], "invalid_request_error");
    Ok(())
}

#[tokio::test]
async fn refuses_an_empty_conversation_and_a_zero_answer_length() -> TestResult {
    let lab = lab(backend()?).await?;
    let empty = json!({ "model": MODEL, "messages": [] });
    let mut zero = question("Hi");
    zero["max_tokens"] = json!(0);

    let empty = lab.ask(&student(), &empty, None).await?;
    let zero = lab.ask(&student(), &zero, None).await?;

    assert_eq!(empty.status, StatusCode::BAD_REQUEST);
    assert_eq!(zero.status, StatusCode::BAD_REQUEST);
    assert_eq!(zero.json()?["error"]["code"], "invalid_request");
    Ok(())
}

#[tokio::test]
async fn answers_a_malformed_body_in_the_openai_error_shape() -> TestResult {
    let lab = lab(backend()?).await?;

    let reply = lab
        .ask(&student(), &json!({ "messages": "not a list" }), None)
        .await?;

    assert_eq!(reply.status, StatusCode::BAD_REQUEST);
    assert_eq!(reply.json()?["error"]["code"], "invalid_request");
    Ok(())
}

#[tokio::test]
async fn says_plainly_when_the_model_service_is_down() -> TestResult {
    let backend = backend()?;
    backend
        .faults()
        .fail_every_call(InferenceError::Unavailable(
            "cannot reach the student router: connection refused 127.0.0.1:8000".to_owned(),
        ));
    let lab = lab(backend).await?;

    let reply = lab
        .ask(&student(), &question("What is a tensor?"), None)
        .await?;

    assert_eq!(reply.status, StatusCode::SERVICE_UNAVAILABLE);
    assert_eq!(
        reply.json()?["error"]["message"],
        "The model is not reachable right now. Try again in a minute."
    );
    assert!(!reply.text.contains("127.0.0.1"), "{}", reply.text);
    Ok(())
}

async fn parity(backend: ScriptedInference) -> Result<(Lab, Arc<ScriptedInference>), Failure> {
    let backend = Arc::new(backend);
    let lab = lab_with(backend.clone()).await?;
    Ok((lab, backend))
}

fn asked(extra: &Value) -> Value {
    let mut body = question("Count to three.");
    body["stream"] = json!(false);
    if let (Some(body), Some(extra)) = (body.as_object_mut(), extra.as_object()) {
        body.extend(extra.clone());
    }
    body
}

fn chunks_of(reply: &Reply) -> Result<Vec<Value>, Failure> {
    Ok(reply
        .events()
        .iter()
        .filter(|event| *event != "[DONE]")
        .map(|event| serde_json::from_str(event))
        .collect::<Result<_, _>>()?)
}

fn refusal(reply: &Reply) -> Result<String, Failure> {
    assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{}", reply.text);
    let error = &reply.json()?["error"];
    assert_eq!(error["type"], "invalid_request_error", "{}", reply.text);
    Ok(error["message"].as_str().unwrap_or_default().to_owned())
}

#[tokio::test]
async fn sampling_stop_seed_and_a_json_schema_reach_the_model_server() -> TestResult {
    let (lab, backend) = parity(backend()?.with_reply(["One", " two", " STOP", " three"])).await?;
    let schema = json!({
        "type": "json_schema",
        "json_schema": { "name": "count", "schema": { "type": "object", "properties": { "n": { "type": "integer" } } } }
    });
    let body = asked(&json!({
        "temperature": 0.4,
        "top_p": 0.8,
        "top_k": 40,
        "seed": 7,
        "stop": "STOP",
        "response_format": schema,
        "n": 1,
        "presence_penalty": 0.5
    }));

    let reply = lab.ask(&student(), &body, None).await?;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    let answer = reply.json()?;
    assert_eq!(answer["choices"][0]["message"]["content"], "One two");
    assert_eq!(answer["choices"][0]["finish_reason"], "stop");
    let sampling = &backend.tool_chats()[0].sampling;
    assert_eq!(sampling.temperature, Some(0.4));
    assert_eq!(sampling.top_p, Some(0.8));
    assert_eq!(sampling.top_k, Some(40));
    assert_eq!(sampling.seed, Some(7));
    assert_eq!(sampling.stop, ["STOP"]);
    let format: Value =
        serde_json::from_str(sampling.response_format.as_deref().unwrap_or("null"))?;
    assert_eq!(format, schema);
    Ok(())
}

#[tokio::test]
async fn json_object_mode_reaches_the_model_server_and_text_mode_sends_nothing() -> TestResult {
    let (lab, backend) = parity(backend()?.with_reply(["{}"])).await?;

    let object = lab
        .ask(
            &student(),
            &asked(&json!({ "response_format": { "type": "json_object" } })),
            None,
        )
        .await?;
    let text = lab
        .ask(
            &student(),
            &asked(&json!({ "response_format": { "type": "text" }, "temperature": 1 })),
            None,
        )
        .await?;

    assert_eq!(object.status, StatusCode::OK, "{}", object.text);
    assert_eq!(text.status, StatusCode::OK, "{}", text.text);
    let sent = backend.tool_chats();
    assert_eq!(
        sent[0].sampling.response_format.as_deref(),
        Some(r#"{"type":"json_object"}"#)
    );
    assert_eq!(sent[1].sampling.response_format, None);
    Ok(())
}

#[tokio::test]
async fn requests_the_gateway_cannot_honour_are_refused_with_what_to_send_instead() -> TestResult {
    let (lab, backend) = parity(backend()?.with_reply(["Hi"])).await?;

    for (extra, expected) in [
        (json!({ "n": 2 }), "returns one answer per request"),
        (json!({ "logprobs": true }), "logprobs are not returned"),
        (json!({ "top_logprobs": 3 }), "logprobs are not returned"),
        (
            json!({ "response_format": { "type": "json_schema" } }),
            "response_format must be",
        ),
        (
            json!({ "response_format": { "type": "grammar" } }),
            "response_format must be",
        ),
        (json!({ "temperature": 3 }), "temperature"),
        (json!({ "top_p": 0 }), "top_p"),
        (json!({ "stop": 4 }), "stop must be"),
        (json!({ "reasoning_effort": "maximum" }), "reasoning_effort"),
    ] {
        let reply = lab.ask(&student(), &asked(&extra), None).await?;
        let message = refusal(&reply)?;
        assert!(message.contains(expected), "{extra}: {message}");
    }
    assert_eq!(backend.chats().len() + backend.tool_chats().len(), 0);
    Ok(())
}

#[tokio::test]
async fn reasoning_effort_turns_thinking_on_and_off_and_the_thinking_comes_back_apart() -> TestResult
{
    let (lab, backend) = parity(
        backend()?
            .with_reasoning(["Add", " them."])
            .with_reply(["Three."]),
    )
    .await?;

    let thought = lab
        .ask(
            &student(),
            &asked(&json!({ "reasoning_effort": "high" })),
            None,
        )
        .await?;
    let streamed = lab
        .ask(
            &student(),
            &asked(&json!({ "reasoning_effort": "low", "stream": true })),
            None,
        )
        .await?;
    let plain = lab
        .ask(
            &student(),
            &asked(&json!({ "reasoning_effort": "none" })),
            None,
        )
        .await?;

    assert_eq!(thought.status, StatusCode::OK, "{}", thought.text);
    let message = &thought.json()?["choices"][0]["message"];
    assert_eq!(message["reasoning_content"], "Add them.");
    assert_eq!(message["content"], "Three.");
    let chunks = chunks_of(&streamed)?;
    let delta = |field: &str| -> String {
        chunks
            .iter()
            .filter_map(|chunk| chunk["choices"][0]["delta"][field].as_str())
            .collect()
    };
    assert_eq!(delta("reasoning_content"), "Add them.");
    assert_eq!(delta("content"), "Three.");
    assert_eq!(plain.status, StatusCode::OK, "{}", plain.text);
    assert_eq!(
        plain.json()?["choices"][0]["message"].get("reasoning_content"),
        None
    );
    let thinking: Vec<Thinking> = backend
        .tool_chats()
        .iter()
        .map(|request| request.thinking)
        .collect();
    assert_eq!(thinking, [Thinking::On, Thinking::On]);
    assert_eq!(backend.chats()[0].thinking, Thinking::Off);
    Ok(())
}

#[tokio::test]
async fn the_usage_chunk_is_sent_once_at_the_end_when_asked_for() -> TestResult {
    let (lab, _) = parity(backend()?.with_reply(["One", " two"])).await?;
    let body = asked(&json!({ "stream": true, "stream_options": { "include_usage": true } }));

    let reply = lab.ask(&student(), &body, None).await?;

    let chunks = chunks_of(&reply)?;
    let with_usage: Vec<&Value> = chunks
        .iter()
        .filter(|chunk| !chunk["usage"].is_null())
        .collect();
    assert_eq!(with_usage.len(), 1, "{}", reply.text);
    assert_eq!(with_usage[0]["choices"], json!([]));
    assert_eq!(with_usage[0]["usage"]["completion_tokens"], 2);
    Ok(())
}

#[tokio::test]
async fn a_text_completion_answers_in_one_body_and_as_a_stream() -> TestResult {
    let (lab, _) = parity(backend()?.with_reply(["fn", " main()"])).await?;
    let prompt = json!({ "model": MODEL, "prompt": "// Rust\n", "max_tokens": 16 });
    let mut streaming = prompt.clone();
    streaming["stream"] = json!(true);

    let collected = lab
        .call(&student(), Method::POST, COMPLETIONS, Some(&prompt))
        .await?;
    let streamed = lab
        .call(&student(), Method::POST, COMPLETIONS, Some(&streaming))
        .await?;

    assert_eq!(collected.status, StatusCode::OK, "{}", collected.text);
    let body = collected.json()?;
    assert_eq!(body["object"], "text_completion");
    assert_eq!(body["choices"][0]["text"], "fn main()");
    assert_eq!(body["choices"][0]["finish_reason"], "stop");
    assert_eq!(body["usage"]["completion_tokens"], 2);
    assert_eq!(streamed.status, StatusCode::OK, "{}", streamed.text);
    assert_eq!(streamed.events().last().map(String::as_str), Some("[DONE]"));
    let text: String = chunks_of(&streamed)?
        .iter()
        .filter_map(|chunk| chunk["choices"][0]["text"].as_str())
        .collect();
    assert_eq!(text, "fn main()");
    Ok(())
}

#[tokio::test]
async fn a_text_completion_refuses_what_it_cannot_do() -> TestResult {
    let (lab, _) = parity(backend()?).await?;

    for (extra, expected) in [
        (json!({ "suffix": "}" }), "suffix is not supported"),
        (json!({ "echo": true }), "logprobs and echo"),
        (json!({ "logprobs": 2 }), "logprobs and echo"),
        (json!({ "n": 3 }), "one answer per request"),
        (json!({ "prompt": ["one", "two"] }), "prompt"),
    ] {
        let mut body = json!({ "model": MODEL, "prompt": "fn" });
        if let (Some(body), Some(extra)) = (body.as_object_mut(), extra.as_object()) {
            body.extend(extra.clone());
        }
        let reply = lab
            .call(&student(), Method::POST, COMPLETIONS, Some(&body))
            .await?;
        let message = refusal(&reply)?;
        assert!(message.contains(expected), "{extra}: {message}");
    }
    Ok(())
}
