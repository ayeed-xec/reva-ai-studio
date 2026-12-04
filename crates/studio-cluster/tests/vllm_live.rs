#![cfg(feature = "live")]

use std::env;
use std::time::Duration;

use studio_cluster::vllm::{RouterConfig, RouterTimeouts, TierRoute, VllmRouter};
use studio_ports::inference::{InferenceBackend, Tier};
use studio_ports::value::SecretText;
use url::Url;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

fn live_route(tier: &str) -> TestResult<TierRoute> {
    let setting = |name: &str| {
        let variable = format!("STUDIO_LIVE_{}_ROUTER_{name}", tier.to_uppercase());
        env::var(&variable).map_err(|_| format!("set {variable} to run the live router test"))
    };
    Ok(TierRoute {
        base_url: Url::parse(&setting("URL")?)?,
        key: SecretText::new(setting("KEY")?),
        embedding_models: Vec::new(),
        vision_models: Vec::new(),
    })
}

#[tokio::test]
async fn both_live_routers_list_the_models_they_serve() -> TestResult {
    let http = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(3))
        .build()?;
    let router = VllmRouter::new(
        http,
        RouterConfig {
            student: live_route("student")?,
            researcher: live_route("researcher")?,
            timeouts: RouterTimeouts::default(),
        },
    )?;

    for tier in [Tier::Student, Tier::Researcher] {
        let models = router.models(tier).await?;
        assert!(!models.is_empty(), "the {tier:?} router lists no models");
    }
    Ok(())
}
