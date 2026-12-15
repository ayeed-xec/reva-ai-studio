use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::support::TestResult;

fn deploy() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../deploy")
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
fn the_notebook_shows_studio_cells_without_the_jupyterlab_chrome() -> TestResult {
    let overrides = overrides()?;
    let style = fs::read_to_string(deploy().join("jupyterlite/reva-theme/style/index.css"))?;
    let theme = fs::read_to_string(deploy().join("jupyterlite/reva-theme/index.js"))?;

    assert_eq!(
        overrides["@jupyterlab/statusbar-extension:plugin"]["visible"],
        false
    );
    assert_eq!(
        overrides["@jupyterlab/docmanager-extension:plugin"]["autosaveInterval"],
        30
    );
    for hidden in [
        "#jp-main-statusbar",
        "#jp-left-stack",
        ".jp-NotebookPanel-toolbar",
    ] {
        assert!(style.contains(hidden), "{hidden} is not hidden");
    }
    for tool in [
        "'Run this cell'",
        "'Move cell up'",
        "'Move cell down'",
        "'Delete cell'",
        "'Explain this error'",
        "'Hint'",
    ] {
        assert!(theme.contains(tool), "{tool} is missing");
    }
    Ok(())
}

#[test]
fn ask_ai_sends_only_the_cell_and_its_error_to_the_studio_page() -> TestResult {
    let theme = fs::read_to_string(deploy().join("jupyterlite/reva-theme/index.js"))?;

    assert!(
        theme.contains(
            "{ type: 'reva-ask', mode, source: cell.model.sharedModel.getSource(), error }"
        )
    );
    assert!(theme.contains("window.location.origin"));
    Ok(())
}

#[test]
fn the_release_build_bundles_the_theme_and_the_overrides() -> TestResult {
    let script = fs::read_to_string(deploy().join("rivo/build-release.sh"))?;
    let image = fs::read_to_string(deploy().join("k8s/Dockerfile"))?;

    assert!(script.contains("jupyter labextension build ."));
    assert!(script.contains("--LiteBuildConfig.federated_extensions="));
    assert!(script.contains("deploy/rivo/jupyterlite/overrides.json"));
    assert!(image.contains("COPY deploy/jupyterlite /src"));
    assert!(image.contains("--LiteBuildConfig.federated_extensions=/src/reva-theme/labextension"));
    assert!(image.contains("/src/overrides.json"));
    assert!(!image.to_lowercase().contains("rivo"));
    Ok(())
}
