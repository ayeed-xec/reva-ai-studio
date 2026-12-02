use axum::http::{Method, StatusCode};
use serde_json::{Value, json};
use studio_ports::inference::InferenceError;

use crate::support::{MODEL, TestResult, backend, lab, question, student, words};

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
