#![cfg(feature = "live")]

use std::env;
use std::num::NonZeroU32;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::Value;
use studio_auth::secret::SecretString;
use studio_cluster::jupyterhub::JupyterHub;
use studio_ports::blobs::BlobKey;
use studio_ports::contract::notebooks::{self, NotebookFixture};
use studio_ports::notebooks::{HubUserName, NotebookRuntime, ServerSpec, ServerState};
use tokio::time::{Instant, sleep};
use url::Url;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

const READY_WITHIN: Duration = Duration::from_secs(180);

struct LiveHub {
    url: Url,
    runtime: JupyterHub,
    bundle: BlobKey,
    http: reqwest::Client,
}

fn setting(name: &str) -> TestResult<String> {
    env::var(name).map_err(|_| format!("set {name} to run the live hub tests").into())
}

fn live_hub() -> TestResult<LiveHub> {
    let url = Url::parse(&setting("STUDIO_HUB_URL")?)?;
    let token = SecretString::from_file(&PathBuf::from(setting("STUDIO_HUB_TOKEN_FILE")?))?;
    let bundle = BlobKey::new(setting("STUDIO_HUB_BUNDLE")?)?;
    let http = reqwest::Client::builder().no_proxy().build()?;
    let runtime = JupyterHub::new(http.clone(), &url, &token)?;
    Ok(LiveHub {
        url,
        runtime,
        bundle,
        http,
    })
}

fn lab_spec(hub: &LiveHub) -> TestResult<ServerSpec> {
    Ok(ServerSpec {
        bundle: Some(hub.bundle.clone()),
        memory_mib: 512.try_into()?,
        gpu_gb: None,
        datasets: Vec::new(),
        execution_timeout_seconds: None,
    })
}

async fn wait_until_running(hub: &LiveHub, user: &HubUserName) -> TestResult {
    let deadline = Instant::now() + READY_WITHIN;
    while hub.runtime.server_state(user).await? != ServerState::Running {
        if Instant::now() > deadline {
            return Err(
                format!("the server of {user} was not running after {READY_WITHIN:?}").into(),
            );
        }
        sleep(Duration::from_secs(1)).await;
    }
    Ok(())
}

#[tokio::test]
async fn hub_meets_the_notebook_contract() -> TestResult {
    let hub = live_hub()?;
    let fixture = NotebookFixture {
        user: HubUserName::new("contract-student")?,
        missing_user: HubUserName::new("contract-nobody")?,
        spec: lab_spec(&hub)?,
    };
    notebooks::run(&hub.runtime, &fixture).await?;
    Ok(())
}

#[tokio::test]
async fn started_server_serves_its_lab_bundle_to_the_minted_token() -> TestResult {
    let hub = live_hub()?;
    let user = HubUserName::new("bundle-student")?;
    hub.runtime.ensure_user(&user).await?;
    hub.runtime.start_server(&user, &lab_spec(&hub)?).await?;
    wait_until_running(&hub, &user).await?;
    let lifetime = NonZeroU32::new(300).ok_or("zero lifetime")?;
    let token = hub.runtime.issue_token(&user, lifetime).await?;
    let lab_folder = hub
        .bundle
        .as_str()
        .rsplit_once('/')
        .map_or("lab", |(folder, _)| folder);
    let contents = hub
        .url
        .join(&format!("user/{user}/api/contents/{lab_folder}"))?;
    let listing: Value = hub
        .http
        .get(contents)
        .header("Authorization", format!("token {}", token.secret.expose()))
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    hub.runtime.revoke_token(&user, &token.id).await?;
    hub.runtime.stop_server(&user).await?;
    let files = listing["content"].as_array().map_or(0, Vec::len);
    assert!(files > 0, "the lab folder {lab_folder} is empty: {listing}");
    assert_eq!(hub.runtime.server_state(&user).await?, ServerState::Stopped);
    Ok(())
}
