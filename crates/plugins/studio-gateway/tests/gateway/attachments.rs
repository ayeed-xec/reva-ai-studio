use std::io::{Cursor, Write as _};
use std::sync::Arc;

use axum::http::StatusCode;
use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use lopdf::content::{Content, Operation};
use lopdf::{Document, Object, Stream, dictionary};
use serde_json::{Value, json};
use studio_gateway::{MAX_FILE_MIB, MAX_IMAGE_MIB, MAX_IMAGES};
use studio_ports::fakes::ScriptedInference;
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use crate::support::{Failure, Lab, MODEL, Reply, TestResult, backend, lab_with, student};

pub(crate) const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR\0\0\0\x01\0\0\0\x01";
const JPEG: &[u8] = b"\xFF\xD8\xFF\xE0\0\x10JFIF\0";
pub(crate) const PDF: &str = "application/pdf";
pub(crate) const DOCX: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.document";

async fn gateway() -> Result<(Lab, Arc<ScriptedInference>), Failure> {
    let backend = Arc::new(backend()?.with_reply(["Seen."]));
    let lab = lab_with(backend.clone()).await?;
    caps(&lab, 60_000).await?;
    Ok((lab, backend))
}

async fn caps(lab: &Lab, prompt: u32) -> Result<Value, Failure> {
    lab.configure(|settings| {
        settings["playground_caps"] = json!({ "prompt_tokens": prompt, "completion_tokens": 64 });
    })
    .await
}

fn data_url(kind: &str, bytes: &[u8]) -> String {
    format!("data:{kind};base64,{}", STANDARD.encode(bytes))
}

fn image(url: &str) -> Value {
    json!({ "type": "image_url", "image_url": { "url": url } })
}

fn file(name: &str, kind: &str, bytes: &[u8]) -> Value {
    json!({ "type": "file", "file": { "filename": name, "file_data": data_url(kind, bytes) } })
}

fn asking(parts: Vec<Value>) -> Value {
    let mut content = vec![json!({ "type": "text", "text": "What does this show?" })];
    content.extend(parts);
    json!({ "model": MODEL, "messages": [{ "role": "user", "content": content }] })
}

fn refusal(reply: &Reply) -> Result<String, Failure> {
    assert_eq!(reply.status, StatusCode::BAD_REQUEST, "{}", reply.text);
    let error = &reply.json()?["error"];
    assert_eq!(error["code"], "invalid_request", "{}", reply.text);
    Ok(error["message"].as_str().unwrap_or_default().to_owned())
}

pub(crate) fn pdf(text: Option<&str>) -> Result<Vec<u8>, Failure> {
    let mut document = Document::with_version("1.5");
    let pages_id = document.new_object_id();
    let font_id = document.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Courier",
    });
    let resources_id =
        document.add_object(dictionary! { "Font" => dictionary! { "F1" => font_id } });
    let operations = text.map_or_else(Vec::new, |text| {
        vec![
            Operation::new("BT", vec![]),
            Operation::new("Tf", vec!["F1".into(), 12.into()]),
            Operation::new("Td", vec![72.into(), 700.into()]),
            Operation::new("Tj", vec![Object::string_literal(text)]),
            Operation::new("ET", vec![]),
        ]
    });
    let content = Content { operations }.encode()?;
    let content_id = document.add_object(Stream::new(dictionary! {}, content));
    let page = document.add_object(dictionary! {
        "Type" => "Page", "Parent" => pages_id, "Contents" => content_id,
        "Resources" => resources_id, "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
    });
    document.objects.insert(
        pages_id,
        Object::Dictionary(
            dictionary! { "Type" => "Pages", "Kids" => vec![page.into()], "Count" => 1 },
        ),
    );
    let catalog_id = document.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
    document.trailer.set("Root", catalog_id);
    let mut bytes = Vec::new();
    document.save_to(&mut bytes)?;
    Ok(bytes)
}

pub(crate) fn docx(extra: &[(&str, &[u8])]) -> Result<Vec<u8>, Failure> {
    let body: &[u8] = br#"<?xml version="1.0"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>Lab record</w:t></w:r></w:p><w:p><w:r><w:t>Kirchhoff's current law holds at every node.</w:t></w:r></w:p></w:body></w:document>"#;
    let mut writer = ZipWriter::new(Cursor::new(Vec::new()));
    let options = SimpleFileOptions::default()
        .compression_method(CompressionMethod::Deflated)
        .large_file(true);
    for (name, bytes) in [("word/document.xml", body)].iter().chain(extra) {
        writer.start_file(*name, options)?;
        writer.write_all(bytes)?;
    }
    Ok(writer.finish()?.into_inner())
}

#[tokio::test]
async fn an_image_reaches_the_model_beside_the_text() -> TestResult {
    let (lab, backend) = gateway().await?;
    let url = data_url("image/png", PNG);

    let reply = lab
        .ask(&student(), &asking(vec![image(&url)]), None)
        .await?;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    let sent = backend.chats();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].messages[0].content, "What does this show?");
    assert_eq!(sent[0].messages[0].images, vec![url]);
    Ok(())
}

#[tokio::test]
async fn an_image_link_is_refused_and_never_fetched() -> TestResult {
    let (lab, backend) = gateway().await?;

    for link in [
        "https://example.com/cat.png",
        "http://169.254.169.254/latest/meta-data",
        "file:///etc/passwd",
    ] {
        let reply = lab
            .ask(&student(), &asking(vec![image(link)]), None)
            .await?;
        let message = refusal(&reply)?;
        assert!(message.contains("does not fetch links"), "{message}");
    }
    assert_eq!(backend.chats().len(), 0);
    Ok(())
}

#[tokio::test]
async fn images_over_the_caps_are_refused() -> TestResult {
    let (lab, backend) = gateway().await?;
    let small = data_url("image/png", PNG);
    let large = data_url("image/png", &[PNG, &vec![0; 2 * 1024 * 1024]].concat());

    lab.state.features.set(&MAX_IMAGES, &json!(1))?;
    lab.state.features.set(&MAX_IMAGE_MIB, &json!(1))?;
    let two = lab
        .ask(
            &student(),
            &asking(vec![image(&small), image(&small)]),
            None,
        )
        .await?;
    let big = lab
        .ask(&student(), &asking(vec![image(&large)]), None)
        .await?;
    lab.state.features.set(&MAX_IMAGES, &json!(0))?;
    let off = lab
        .ask(&student(), &asking(vec![image(&small)]), None)
        .await?;

    let message = refusal(&two)?;
    assert!(message.contains("at most 1 in one request"), "{message}");
    let message = refusal(&big)?;
    assert!(message.contains("larger than 1 MiB"), "{message}");
    let message = refusal(&off)?;
    assert!(message.contains("Image input is turned off"), "{message}");
    assert_eq!(backend.chats().len(), 0);
    Ok(())
}

#[tokio::test]
async fn content_that_is_not_what_it_declares_is_refused() -> TestResult {
    let (lab, backend) = gateway().await?;

    let disguised = lab
        .ask(
            &student(),
            &asking(vec![image(&data_url("image/png", JPEG))]),
            None,
        )
        .await?;
    let not_an_image = lab
        .ask(
            &student(),
            &asking(vec![image(&data_url("image/svg+xml", b"<svg/>"))]),
            None,
        )
        .await?;
    let not_a_pdf = lab
        .ask(
            &student(),
            &asking(vec![file("notes.pdf", PDF, b"MZ\x90\0 not a pdf")]),
            None,
        )
        .await?;
    let word_as_pdf = lab
        .ask(
            &student(),
            &asking(vec![file("record.pdf", PDF, &docx(&[])?)]),
            None,
        )
        .await?;
    let broken = lab
        .ask(
            &student(),
            &asking(vec![image("data:image/png;base64,%%%")]),
            None,
        )
        .await?;

    let message = refusal(&disguised)?;
    assert!(message.contains("is not a image/png image"), "{message}");
    let message = refusal(&not_an_image)?;
    assert!(message.contains("PNG, JPEG, WebP and GIF"), "{message}");
    let message = refusal(&not_a_pdf)?;
    assert!(message.contains("is not a PDF or Word"), "{message}");
    let message = refusal(&word_as_pdf)?;
    assert!(message.contains("content is a Word document"), "{message}");
    let message = refusal(&broken)?;
    assert!(message.contains("not a base64 data URL"), "{message}");
    assert_eq!(backend.chats().len(), 0);
    Ok(())
}

#[tokio::test]
async fn a_pdf_reaches_the_model_as_text_labelled_with_its_name() -> TestResult {
    let (lab, backend) = gateway().await?;
    let bytes = pdf(Some("Hooke's law: stress is proportional to strain."))?;

    let reply = lab
        .ask(
            &student(),
            &asking(vec![file("week3.pdf", PDF, &bytes)]),
            None,
        )
        .await?;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    let sent = backend.chats();
    let content = &sent[0].messages[0].content;
    assert!(content.starts_with("What does this show?\n"), "{content}");
    assert!(
        content.contains("Attached file \"week3.pdf\" (PDF)."),
        "{content}"
    );
    assert!(
        content.contains("stress is proportional to strain"),
        "{content}"
    );
    assert_eq!(sent[0].messages[0].images.len(), 0);
    Ok(())
}

#[tokio::test]
async fn a_scanned_pdf_without_text_is_refused_in_plain_words() -> TestResult {
    let (lab, _) = gateway().await?;

    let reply = lab
        .ask(
            &student(),
            &asking(vec![file("scan.pdf", PDF, &pdf(None)?)]),
            None,
        )
        .await?;

    let message = refusal(&reply)?;
    assert!(message.contains("no text was found"), "{message}");
    assert!(message.contains("send the pages as images"), "{message}");
    Ok(())
}

#[tokio::test]
async fn a_word_file_reaches_the_model_as_text_labelled_with_its_name() -> TestResult {
    let (lab, backend) = gateway().await?;

    let reply = lab
        .ask(
            &student(),
            &asking(vec![file("record.docx", DOCX, &docx(&[])?)]),
            None,
        )
        .await?;

    assert_eq!(reply.status, StatusCode::OK, "{}", reply.text);
    let content = &backend.chats()[0].messages[0].content;
    assert!(
        content.contains("Attached file \"record.docx\" (Word document)."),
        "{content}"
    );
    assert!(
        content.contains("Lab record\nKirchhoff's current law holds at every node."),
        "{content}"
    );
    Ok(())
}

#[tokio::test]
async fn an_oversized_or_bomb_word_file_is_refused() -> TestResult {
    let (lab, backend) = gateway().await?;
    let zeros = vec![0u8; 60 * 1024 * 1024];
    let bomb = docx(&[("word/media/padding.bin", &zeros)])?;
    let macros = docx(&[("word/vbaProject.bin", b"\xD0\xCF\x11\xE0")])?;
    let padded = docx(&[("word/media/photo.bin", &random(2 * 1024 * 1024))])?;

    let bombed = lab
        .ask(
            &student(),
            &asking(vec![file("bomb.docx", DOCX, &bomb)]),
            None,
        )
        .await?;
    let with_macros = lab
        .ask(
            &student(),
            &asking(vec![file("m.docx", DOCX, &macros)]),
            None,
        )
        .await?;
    lab.state.features.set(&MAX_FILE_MIB, &json!(1))?;
    let oversized = lab
        .ask(
            &student(),
            &asking(vec![file("big.docx", DOCX, &padded)]),
            None,
        )
        .await?;

    let message = refusal(&bombed)?;
    assert!(message.contains("unpacks to far more"), "{message}");
    let message = refusal(&with_macros)?;
    assert!(message.contains("contains macros"), "{message}");
    let message = refusal(&oversized)?;
    assert!(message.contains("larger than 1 MiB"), "{message}");
    assert_eq!(backend.chats().len(), 0);
    Ok(())
}

fn random(length: usize) -> Vec<u8> {
    let mut state = 0x2545_F491_4F6C_DD1Du64;
    (0..length)
        .map(|_| {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state.to_le_bytes()[0]
        })
        .collect()
}

#[tokio::test]
async fn audio_and_attachments_outside_user_messages_are_refused() -> TestResult {
    let (lab, backend) = gateway().await?;
    let audio = asking(vec![
        json!({ "type": "input_audio", "input_audio": { "data": "AAAA", "format": "wav" } }),
    ]);
    let from_assistant = json!({ "model": MODEL, "messages": [
        { "role": "user", "content": "Hi" },
        { "role": "assistant", "content": [image(&data_url("image/png", PNG))] },
        { "role": "user", "content": "And?" }
    ] });
    let by_id = asking(vec![
        json!({ "type": "file", "file": { "file_id": "file-123" } }),
    ]);

    let message = refusal(&lab.ask(&student(), &audio, None).await?)?;
    assert!(message.contains("\"input_audio\""), "{message}");
    assert!(message.contains("audio is not read"), "{message}");
    let message = refusal(&lab.ask(&student(), &from_assistant, None).await?)?;
    assert!(message.contains("only user messages"), "{message}");
    let message = refusal(&lab.ask(&student(), &by_id, None).await?)?;
    assert!(message.contains("file_id is not supported"), "{message}");
    assert_eq!(backend.chats().len(), 0);
    Ok(())
}

#[tokio::test]
async fn a_lab_token_cannot_send_images_or_files() -> TestResult {
    let (lab, backend) = gateway().await?;
    let ananya = lab.enrolled_student().await?;
    let token = lab.mint(&ananya, "g09-class").await?;

    let with_image = lab
        .ask(
            &ananya,
            &asking(vec![image(&data_url("image/png", PNG))]),
            Some(&token),
        )
        .await?;
    let with_file = lab
        .ask(
            &ananya,
            &asking(vec![file("record.docx", DOCX, &docx(&[])?)]),
            Some(&token),
        )
        .await?;

    for refused in [&with_image, &with_file] {
        assert_eq!(refused.status, StatusCode::FORBIDDEN, "{}", refused.text);
        let error = &refused.json()?["error"];
        assert_eq!(error["code"], "attachments_not_allowed_in_lab");
    }
    assert_eq!(backend.chats().len(), 0);
    Ok(())
}

#[tokio::test]
async fn images_count_against_the_prompt_cap_and_usage_is_what_the_engine_reports() -> TestResult {
    let (lab, _) = gateway().await?;
    caps(&lab, 1_000).await?;
    let url = data_url("image/png", PNG);

    let over = lab
        .ask(&student(), &asking(vec![image(&url)]), None)
        .await?;
    caps(&lab, 4_000).await?;
    let within = lab
        .ask(&student(), &asking(vec![image(&url)]), None)
        .await?;

    assert_eq!(over.status, StatusCode::BAD_REQUEST, "{}", over.text);
    assert_eq!(over.json()?["error"]["code"], "prompt_over_cap");
    assert_eq!(within.status, StatusCode::OK, "{}", within.text);
    assert_eq!(within.json()?["usage"]["prompt_tokens"], 4);
    let rows = lab.sources(2).await?;
    let answered: Vec<_> = rows
        .iter()
        .filter(|row| row.outcome == "completed")
        .collect();
    assert_eq!(answered.len(), 1, "{rows:?}");
    assert_eq!(answered[0].prompt_tokens, 4);
    Ok(())
}
