use std::time::Duration;

use async_trait::async_trait;
use studio_ports::blobs::BlobKey;
use studio_ports::contract::ContractViolation;
use studio_ports::contract::identity::SignInFixture;
use studio_ports::contract::inference::InferenceFixture;
use studio_ports::contract::metrics::MetricsFixture;
use studio_ports::contract::notebooks::NotebookFixture;
use studio_ports::contract::notifier::NotifierFixture;
use studio_ports::contract::{self, Checked};
use studio_ports::fakes::{
    CollectingNotifier, InMemoryBlobStore, InMemoryNotebooks, RecordedMetrics,
    ScriptedIdentityProvider, ScriptedInference,
};
use studio_ports::gpu::{GpuDevice, NodeName};
use studio_ports::identity::EmailAddress;
use studio_ports::identity::{GroupId, PendingSignIn, SignInCallback, Subject, VerifiedIdentity};
use studio_ports::inference::{ModelId, Tier};
use studio_ports::metrics::{GpuMetric, Point, RangeQuery, ServingMetric};
use studio_ports::notebooks::{HubUserName, ServerSpec};
use studio_ports::notifier::{ChannelName, Recipient};
use time::OffsetDateTime;

struct ApproveAs<'a> {
    provider: &'a ScriptedIdentityProvider,
    person: VerifiedIdentity,
}

#[async_trait]
impl SignInFixture for ApproveAs<'_> {
    fn subject(&self) -> &Subject {
        &self.person.subject
    }

    async fn approve(&self, pending: &PendingSignIn) -> Result<SignInCallback, ContractViolation> {
        Ok(self.provider.approve(pending, self.person.clone()))
    }
}

#[tokio::test]
async fn scripted_identity_provider_meets_contract() -> Result<(), ContractViolation> {
    let provider = ScriptedIdentityProvider::new("https://login.example.org/authorize");
    let person = VerifiedIdentity {
        subject: Subject::new("entra-object-7").during("fixture")?,
        name: "Asha Rao".to_owned(),
        email: None,
        groups: vec![GroupId::new("cse-faculty").during("fixture")?],
    };
    contract::identity::run(
        &provider,
        &ApproveAs {
            provider: &provider,
            person,
        },
    )
    .await
}

#[tokio::test]
async fn scripted_inference_meets_contract_on_both_tiers() -> Result<(), ContractViolation> {
    for (tier, prefix) in [(Tier::Student, "student"), (Tier::Researcher, "researcher")] {
        let fixture = InferenceFixture {
            tier,
            chat_model: ModelId::new(format!("{prefix}-chat")).during("fixture")?,
            embedding_model: ModelId::new(format!("{prefix}-embed")).during("fixture")?,
            missing_model: ModelId::new("not-served").during("fixture")?,
        };
        let backend = ScriptedInference::new()
            .with_chat_model(tier, fixture.chat_model.clone())
            .with_embedding_model(tier, fixture.embedding_model.clone())
            .with_reply(["One", " token", " at", " a", " time."]);
        contract::inference::run(&backend, &fixture).await?;
    }
    Ok(())
}

#[tokio::test]
async fn in_memory_notebooks_meet_contract() -> Result<(), ContractViolation> {
    let fixture = NotebookFixture {
        user: HubUserName::new("contract-student").during("fixture")?,
        missing_user: HubUserName::new("contract-nobody").during("fixture")?,
        spec: ServerSpec {
            bundle: Some(BlobKey::new("labs/numpy-basics/v1/bundle.zip").during("fixture")?),
            memory_mib: 1024.try_into().during("fixture")?,
            gpu_gb: None,
            datasets: Vec::new(),
            execution_timeout_seconds: None,
        },
    };
    contract::notebooks::run(&InMemoryNotebooks::new(), &fixture).await
}

#[tokio::test]
async fn recorded_metrics_meet_contract() -> Result<(), ContractViolation> {
    let node = NodeName::new("worker-2").during("fixture")?;
    let start = OffsetDateTime::UNIX_EPOCH;
    let minute = Duration::from_secs(60);
    let fixture = MetricsFixture {
        metric: GpuMetric::MemoryUsed,
        present: GpuDevice::mig(node.clone(), 1, 3),
        absent: GpuDevice::mig(node, 1, 4),
        window: RangeQuery::new(start + minute, start + minute * 10, minute).during("fixture")?,
        model: ModelId::new("student-chat").during("fixture")?,
    };
    let metrics = RecordedMetrics::new();
    let samples = [0_u32, 2, 5, 12].map(|minutes| Point {
        at: start + minute * minutes,
        value: f64::from(minutes) * 1e9,
    });
    metrics.record_gpu(&fixture.present, fixture.metric, samples);
    metrics.record_serving(&fixture.model, ServingMetric::RequestsWaiting, 3.0);
    contract::metrics::run(&metrics, &fixture).await
}

#[tokio::test]
async fn in_memory_blob_store_meets_contract() -> Result<(), ContractViolation> {
    let store = InMemoryBlobStore::new();
    let root = BlobKey::new("contract/blobs").during("fixture")?;
    contract::blobs::run(&store, &root).await
}

#[tokio::test]
async fn collecting_notifier_meets_contract() -> Result<(), ContractViolation> {
    for deliverable in [
        Recipient::Email(EmailAddress::new("lab-notices@example.org").during("fixture")?),
        Recipient::Channel(ChannelName::new("gpu-operations").during("fixture")?),
    ] {
        let fixture = NotifierFixture {
            deliverable,
            undeliverable: None,
        };
        contract::notifier::run(&CollectingNotifier::new(), &fixture).await?;
    }
    Ok(())
}
