use std::time::Duration;

use futures::TryStreamExt;
use studio_ports::blobs::{BlobError, BlobKey, BlobStore};
use studio_ports::fakes::{
    CollectingNotifier, Faults, InMemoryBlobStore, InMemoryNotebooks, RecordedMetrics,
    ScriptedIdentityProvider, ScriptedInference,
};
use studio_ports::identity::EmailAddress;
use studio_ports::identity::{IdentityError, IdentityProvider};
use studio_ports::inference::{
    ChatMessage, ChatRequest, InferenceBackend, InferenceError, ModelId, Role, StreamEvent,
    Thinking, Tier,
};
use studio_ports::metrics::{GpuMetric, MetricsError, MetricsSource};
use studio_ports::notebooks::{HubUserName, NotebookError, NotebookRuntime};
use studio_ports::notifier::{Notification, Notifier, NotifyError, Recipient};
use tokio::time::Instant;

type TestResult = Result<(), Box<dyn std::error::Error>>;

fn unavailable() -> BlobError {
    BlobError::Unavailable("disk unplugged".to_owned())
}

#[tokio::test(start_paused = true)]
async fn delays_each_call_by_the_configured_latency() {
    let faults: Faults<BlobError> = Faults::new();
    faults.delay_each_call(Duration::from_millis(250));
    let started = Instant::now();
    assert_eq!(faults.admit().await, Ok(()));
    assert_eq!(faults.admit().await, Ok(()));
    assert_eq!(started.elapsed(), Duration::from_millis(500));
}

#[tokio::test]
async fn queued_failures_apply_once_each_in_order() {
    let faults = Faults::new();
    faults.fail_next_call(unavailable());
    faults.fail_next_call(BlobError::Unavailable("second".to_owned()));
    assert_eq!(faults.admit().await, Err(unavailable()));
    assert_eq!(
        faults.admit().await,
        Err(BlobError::Unavailable("second".to_owned()))
    );
    assert_eq!(faults.admit().await, Ok(()));
}

#[tokio::test]
async fn permanent_failure_applies_after_queue_until_healed() {
    let faults = Faults::new();
    faults.fail_every_call(unavailable());
    faults.fail_next_call(BlobError::Unavailable("first".to_owned()));
    assert_eq!(
        faults.admit().await,
        Err(BlobError::Unavailable("first".to_owned()))
    );
    assert_eq!(faults.admit().await, Err(unavailable()));
    assert_eq!(faults.admit().await, Err(unavailable()));
    faults.heal();
    assert_eq!(faults.admit().await, Ok(()));
}

#[tokio::test(start_paused = true)]
async fn healing_removes_latency() {
    let faults: Faults<BlobError> = Faults::new();
    faults.delay_each_call(Duration::from_secs(5));
    faults.heal();
    let started = Instant::now();
    assert_eq!(faults.admit().await, Ok(()));
    assert_eq!(started.elapsed(), Duration::ZERO);
}

#[tokio::test]
async fn blob_store_failure_leaves_nothing_stored() -> TestResult {
    let store = InMemoryBlobStore::new();
    let key = BlobKey::new("submissions/lab-1/r23cs0412.ipynb")?;
    store.faults().fail_next_call(unavailable());
    assert_eq!(store.put(&key, b"{}".to_vec()).await, Err(unavailable()));
    assert_eq!(store.get(&key).await, Err(BlobError::NotFound(key)));
    Ok(())
}

#[tokio::test]
async fn every_fake_reports_its_injected_failure() -> TestResult {
    let identity = ScriptedIdentityProvider::new("https://login.example.org/authorize");
    let refused = IdentityError::Unavailable("tenant offline".to_owned());
    identity.faults().fail_next_call(refused.clone());
    assert_eq!(identity.begin_sign_in().await, Err(refused));

    let inference = ScriptedInference::new();
    let down = InferenceError::Unavailable("router restarting".to_owned());
    inference.faults().fail_next_call(down.clone());
    assert_eq!(inference.models(Tier::Student).await, Err(down));

    let notebooks = InMemoryNotebooks::new();
    let hub_down = NotebookError::Unavailable("hub restarting".to_owned());
    notebooks.faults().fail_next_call(hub_down.clone());
    let user = HubUserName::new("r23cs0412")?;
    assert_eq!(notebooks.ensure_user(&user).await, Err(hub_down));

    let metrics = RecordedMetrics::new();
    let no_prometheus = MetricsError::Unavailable("proxy timed out".to_owned());
    metrics.faults().fail_next_call(no_prometheus.clone());
    assert_eq!(
        metrics.gpu_now(GpuMetric::Temperature, &[]).await,
        Err(no_prometheus)
    );

    let notifier = CollectingNotifier::new();
    let no_mail = NotifyError::Unavailable("mail server timed out".to_owned());
    notifier.faults().fail_next_call(no_mail.clone());
    let notification = Notification {
        recipient: Recipient::Email(EmailAddress::new("lab-notices@example.org")?),
        subject: "Grade released".to_owned(),
        body: "Lab 4 grades are available.".to_owned(),
    };
    assert_eq!(notifier.send(&notification).await, Err(no_mail));
    assert_eq!(notifier.sent().len(), 0);
    Ok(())
}

#[tokio::test(start_paused = true)]
async fn inference_latency_delays_first_token_and_interval_paces_the_rest() -> TestResult {
    let model = ModelId::new("student-chat")?;
    let backend = ScriptedInference::new()
        .with_chat_model(Tier::Student, model.clone())
        .with_reply(["a", "b", "c"])
        .with_token_interval(Duration::from_millis(100));
    backend.faults().delay_each_call(Duration::from_secs(2));
    let request = ChatRequest {
        model,
        messages: vec![ChatMessage {
            role: Role::User,
            content: "Spell abc".to_owned(),
            images: Vec::new(),
        }],
        max_tokens: 16.try_into()?,
        thinking: Thinking::ModelDefault,
        user: None,
    };
    let started = Instant::now();
    let stream = backend.chat(Tier::Student, request).await?;
    assert_eq!(started.elapsed(), Duration::from_secs(2));
    let events: Vec<StreamEvent> = stream.try_collect().await?;
    assert_eq!(started.elapsed(), Duration::from_millis(2300));
    assert_eq!(events.len(), 4);
    Ok(())
}
