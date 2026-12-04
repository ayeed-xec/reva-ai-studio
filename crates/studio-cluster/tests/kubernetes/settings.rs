use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;

use studio_auth::secret::SecretString;
use studio_cluster::kubernetes::{KubernetesSettings, SettingsError};
use studio_compute::provider::ComputeProvider;

use crate::support::fake_api::{API_PATH, FakeKubernetes};
use crate::support::{TOKEN, TestResult, settings};

fn token_file(contents: &str, mode: u32) -> TestResult<PathBuf> {
    let path = std::env::temp_dir().join(format!(
        "studio-cluster-token-{}-{mode:o}",
        std::process::id()
    ));
    fs::write(&path, contents)?;
    fs::set_permissions(&path, fs::Permissions::from_mode(mode))?;
    Ok(path)
}

#[tokio::test]
async fn cluster_section_of_studio_toml_connects_with_the_token_file() -> TestResult {
    let fake = FakeKubernetes::start().await?;
    let token = token_file(&format!("{TOKEN}\n"), 0o600)?;
    let text = format!(
        r#"
        base_url = "{base}"
        kubernetes_path = "{API_PATH}"
        token_file = "{token}"
        namespaces = ["reva-finetune", "reva-notebooks"]
        gpu_resources = ["nvidia.com/gpu", "nvidia.com/mig-2g.48gb"]
        "#,
        base = fake.base,
        token = token.display(),
    );

    let settings: KubernetesSettings = toml::from_str(&text)?;
    let reading = settings.connect()?.gpu_nodes(&[]).await?;

    assert_eq!(reading.nodes.len(), 3);
    Ok(())
}

#[tokio::test]
async fn a_token_file_every_user_can_read_is_refused() -> TestResult {
    let fake = FakeKubernetes::start().await?;
    let mut settings = settings(&fake);
    settings.token_file = token_file(TOKEN, 0o644)?.into();

    let refused = settings.connect().err();

    assert!(matches!(refused, Some(SettingsError::Token(_))));
    Ok(())
}

#[tokio::test]
async fn an_empty_namespace_list_says_what_to_set() -> TestResult {
    let fake = FakeKubernetes::start().await?;
    let mut settings = settings(&fake);
    settings.namespaces.clear();

    let refused = settings.connect_with(SecretString::new(TOKEN)).err();

    assert!(matches!(refused, Some(SettingsError::NoNamespaces)));
    assert!(
        refused
            .map(|error| error.to_string())
            .unwrap_or_default()
            .starts_with("[compute] namespaces is empty")
    );
    Ok(())
}

#[tokio::test]
async fn a_malformed_gpu_resource_name_is_refused() -> TestResult {
    let fake = FakeKubernetes::start().await?;
    let mut settings = settings(&fake);
    settings.gpu_resources = vec!["nvidia.com/MIG 2g".to_owned()];

    let refused = settings.connect_with(SecretString::new(TOKEN)).err();

    assert!(matches!(refused, Some(SettingsError::Invalid(_))));
    Ok(())
}
