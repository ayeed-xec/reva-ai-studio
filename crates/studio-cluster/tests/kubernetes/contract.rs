use studio_compute::contract::{self, ComputeFixture};
use studio_compute::names::{ImageRef, Namespace};

use crate::support::fake_api::FakeKubernetes;
use crate::support::{NAMESPACE, TestResult, provider};

#[tokio::test]
async fn kubernetes_provider_meets_the_compute_contract() -> TestResult {
    let fake = FakeKubernetes::start().await?;
    let fixture = ComputeFixture {
        allowed: Namespace::new(NAMESPACE)?,
        forbidden: Namespace::new("kube-system")?,
        image: ImageRef::new("registry.example.org/reva/session:1.0")?,
    };

    contract::run(&provider(&fake)?, &fixture).await?;
    Ok(())
}
