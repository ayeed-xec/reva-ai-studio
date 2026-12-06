use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::support::TestResult;

fn deploy() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../deploy/rivo")
}

fn overrides() -> Result<Value, Box<dyn std::error::Error + Send + Sync>> {
    Ok(serde_json::from_str(&fs::read_to_string(
        deploy().join("jupyterlite/overrides.json"),
    )?)?)
}

#[test]
fn the_browser_notebook_starts_the_preferred_kernel_without_asking() -> TestResult {
    let overrides = overrides()?;

    assert_eq!(
        overrides["@jupyterlab/notebook-extension:tracker"]["autoStartDefaultKernel"],
        true
    );
    Ok(())
}

#[test]
fn the_browser_notebook_opens_one_document_in_the_studio_theme() -> TestResult {
    let overrides = overrides()?;
    let settings: Value = serde_json::from_str(&fs::read_to_string(
        deploy().join("jupyterlite/jupyter-lite.json"),
    )?)?;
    let theme = fs::read_to_string(deploy().join("jupyterlite/reva-theme/index.js"))?;

    assert_eq!(
        overrides["@jupyterlab/apputils-extension:themes"]["theme"],
        "REVA Studio"
    );
    assert_eq!(
        overrides["@jupyterlab/application-extension:shell"]["startMode"],
        "single"
    );
    assert!(
        settings["jupyter-config-data"]["disabledExtensions"]
            .as_array()
            .is_some_and(
                |disabled| disabled.contains(&Value::from("@jupyterlab/launcher-extension:plugin"))
            )
    );
    assert!(theme.contains("name: 'REVA Studio'"));
    assert!(theme.contains("get('notebook')"));
    Ok(())
}

#[test]
fn the_slim_toolbar_has_run_all_restart_add_code_and_add_text() -> TestResult {
    let overrides = overrides()?;
    let labels: Vec<&str> = overrides["@jupyterlab/notebook-extension:panel"]["toolbar"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|item| item["label"].as_str())
        .collect();

    assert_eq!(labels, ["Run all", "Restart", "Add code", "Add text"]);
    Ok(())
}

#[test]
fn the_release_build_bundles_the_theme_and_the_overrides() -> TestResult {
    let script = fs::read_to_string(deploy().join("build-release.sh"))?;

    assert!(script.contains("jupyter labextension build ."));
    assert!(script.contains("--LiteBuildConfig.federated_extensions="));
    assert!(script.contains("deploy/rivo/jupyterlite/overrides.json"));
    Ok(())
}
