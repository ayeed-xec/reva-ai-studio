use futures::TryStreamExt;
use studio_ports::blobs::BlobKey;
use studio_ports::fakes::{
    InMemoryNotebooks, RecordedMetrics, ScriptedIdentityProvider, ScriptedInference,
};
use studio_ports::gpu::{GpuDevice, NodeName};
use studio_ports::identity::{IdentityError, IdentityProvider, Subject, VerifiedIdentity};
use studio_ports::inference::{
    ChatRequest, CompletionRequest, EmbeddingRequest, Finish, FinishReason, InferenceBackend,
    InferenceError, ModelId, Sampling, StreamEvent, Thinking, Tier, Usage,
};
use studio_ports::metrics::{GpuMetric, MetricsSource, Point, Reading};
use studio_ports::notebooks::{HubUserName, NotebookRuntime, ServerSpec};
use time::OffsetDateTime;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn person() -> Result<VerifiedIdentity, Box<dyn std::error::Error>> {
    Ok(VerifiedIdentity {
        subject: Subject::new("entra-object-7")?,
        name: "Asha Rao".to_owned(),
        email: None,
        groups: Vec::new(),
    })
}

#[tokio::test]
async fn sign_in_is_refused_when_the_verifier_was_swapped() -> TestResult {
    let provider = ScriptedIdentityProvider::new("https://login.example.org/authorize");
    let pending = provider.begin_sign_in().await?;
    let callback = provider.approve(&pending, person()?);
    let mut tampered = pending.clone();
    tampered.verifier = provider.begin_sign_in().await?.verifier;
    assert!(matches!(
        provider.complete_sign_in(&tampered, &callback).await,
        Err(IdentityError::CodeRejected(_))
    ));
    Ok(())
}

#[tokio::test]
async fn answer_is_cut_at_max_tokens_and_marked_as_length() -> TestResult {
    let model = ModelId::new("student-chat")?;
    let backend = ScriptedInference::new()
        .with_chat_model(Tier::Student, model.clone())
        .with_reply(["one", " two", " three"]);
    let request = CompletionRequest {
        model,
        prompt: "Count to three".to_owned(),
        max_tokens: 2.try_into()?,
        sampling: Sampling::default(),
        user: None,
    };
    let events: Vec<StreamEvent> = backend
        .complete(Tier::Student, request)
        .await?
        .try_collect()
        .await?;
    assert_eq!(
        events,
        vec![
            StreamEvent::Token("one".to_owned()),
            StreamEvent::Token(" two".to_owned()),
            StreamEvent::Finished(Finish {
                reason: FinishReason::Length,
                usage: Usage {
                    prompt_tokens: 3,
                    completion_tokens: 2
                },
            }),
        ]
    );
    Ok(())
}

#[tokio::test]
async fn models_are_served_only_on_their_tier() -> TestResult {
    let model = ModelId::new("researcher-chat")?;
    let backend = ScriptedInference::new().with_chat_model(Tier::Researcher, model.clone());
    let request = ChatRequest {
        model: model.clone(),
        messages: Vec::new(),
        max_tokens: 8.try_into()?,
        thinking: Thinking::ModelDefault,
        user: None,
    };
    assert!(matches!(
        backend.chat(Tier::Student, request).await,
        Err(InferenceError::ModelNotFound(missing)) if missing == model
    ));
    Ok(())
}

#[tokio::test]
async fn chat_model_refuses_embedding_requests() -> TestResult {
    let model = ModelId::new("student-chat")?;
    let backend = ScriptedInference::new().with_chat_model(Tier::Student, model.clone());
    let request = EmbeddingRequest {
        model,
        inputs: vec!["text".to_owned()],
        user: None,
    };
    assert!(matches!(
        backend.embed(Tier::Student, request).await,
        Err(InferenceError::Rejected(_))
    ));
    Ok(())
}

#[tokio::test]
async fn equal_inputs_embed_equally() -> TestResult {
    let model = ModelId::new("student-embed")?;
    let backend = ScriptedInference::new().with_embedding_model(Tier::Student, model.clone());
    let inputs = ["same text", "other text", "same text"]
        .map(str::to_owned)
        .to_vec();
    let embeddings = backend
        .embed(
            Tier::Student,
            EmbeddingRequest {
                model,
                inputs,
                user: None,
            },
        )
        .await?
        .vectors;
    assert_eq!(embeddings.first(), embeddings.get(2));
    assert_ne!(embeddings.first(), embeddings.get(1));
    Ok(())
}

#[tokio::test]
async fn running_server_keeps_the_spec_it_started_with() -> TestResult {
    let hub = InMemoryNotebooks::new();
    let user = HubUserName::new("r23cs0412")?;
    let lab = ServerSpec {
        bundle: Some(BlobKey::new("labs/transformers-101/v2/bundle.zip")?),
        memory_mib: 2048.try_into()?,
        gpu_gb: None,
        datasets: Vec::new(),
        execution_timeout_seconds: None,
    };
    let other = ServerSpec {
        bundle: None,
        memory_mib: 512.try_into()?,
        gpu_gb: None,
        datasets: Vec::new(),
        execution_timeout_seconds: None,
    };
    hub.ensure_user(&user).await?;
    hub.start_server(&user, &lab).await?;
    hub.start_server(&user, &other).await?;
    assert_eq!(hub.running_spec(&user), Some(lab));
    hub.stop_server(&user).await?;
    assert_eq!(hub.running_spec(&user), None);
    Ok(())
}

#[tokio::test]
async fn revoked_token_is_no_longer_live() -> TestResult {
    let hub = InMemoryNotebooks::new();
    let user = HubUserName::new("r23cs0412")?;
    hub.ensure_user(&user).await?;
    let token = hub.issue_token(&user, 600.try_into()?).await?;
    assert!(hub.is_token_live(&user, &token.id));
    hub.revoke_token(&user, &token.id).await?;
    assert!(!hub.is_token_live(&user, &token.id));
    Ok(())
}

#[tokio::test]
async fn current_reading_is_the_latest_sample_whatever_the_recording_order() -> TestResult {
    let metrics = RecordedMetrics::new();
    let device = GpuDevice::whole(NodeName::new("worker-2")?, 0);
    let at = |seconds| OffsetDateTime::UNIX_EPOCH + std::time::Duration::from_secs(seconds);
    metrics.record_gpu(
        &device,
        GpuMetric::Temperature,
        [Point {
            at: at(120),
            value: 71.0,
        }],
    );
    metrics.record_gpu(
        &device,
        GpuMetric::Temperature,
        [Point {
            at: at(60),
            value: 64.0,
        }],
    );
    let readings = metrics
        .gpu_now(GpuMetric::Temperature, std::slice::from_ref(&device))
        .await?;
    assert_eq!(
        readings.first().map(|reading| reading.reading),
        Some(Reading::Value(71.0))
    );
    let power = metrics.gpu_now(GpuMetric::Power, &[device]).await?;
    assert_eq!(
        power.first().map(|reading| reading.reading),
        Some(Reading::NoData)
    );
    Ok(())
}
