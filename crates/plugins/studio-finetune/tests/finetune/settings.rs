use studio_finetune::config::{FinetuneConfig, Settings, SettingsError};

use crate::support::{CONFIG, TestResult, settings};

fn refusal(text: &str) -> Result<String, Box<dyn std::error::Error>> {
    let config: FinetuneConfig = toml::from_str(text)?;
    Ok(Settings::try_from(config)
        .err()
        .map(|error: SettingsError| error.to_string())
        .unwrap_or_default())
}

#[test]
fn reads_the_fine_tune_section() -> TestResult {
    settings(CONFIG)?;
    Ok(())
}

#[test]
fn refuses_a_namespace_that_kubernetes_would_refuse() -> TestResult {
    let text = CONFIG.replace("\"reva-finetune\"", "\"Reva_Finetune\"");

    assert!(refusal(&text)?.starts_with("finetune.namespace: namespace `Reva_Finetune`"));
    Ok(())
}

#[test]
fn refuses_an_empty_trainer_command() -> TestResult {
    let text = CONFIG.replace("[\"python\", \"-m\", \"reva_train\"]", "[]");

    assert_eq!(
        refusal(&text)?,
        "finetune.trainer_command must name the program that starts training"
    );
    Ok(())
}

#[test]
fn refuses_a_model_listed_twice() -> TestResult {
    let text = CONFIG.replace("Qwen/Qwen2.5-0.5B", "meta-llama/Llama-3.2-1B");

    assert_eq!(
        refusal(&text)?,
        "finetune.models lists `meta-llama/Llama-3.2-1B` more than once"
    );
    Ok(())
}

#[test]
fn refuses_a_model_path_that_leaves_the_catalogue() -> TestResult {
    let text = CONFIG.replace("Qwen/Qwen2.5-0.5B", "../Qwen2.5-0.5B");

    assert!(refusal(&text)?.starts_with("finetune.models.id: base model `../Qwen2.5-0.5B`"));
    Ok(())
}

#[test]
fn refuses_an_empty_model_catalogue() -> TestResult {
    let start = CONFIG
        .find("models = [")
        .ok_or("the fixture lists no models")?;
    let text = format!("{}models = []\n", &CONFIG[..start]);

    assert_eq!(
        refusal(&text)?,
        "finetune.models must list at least one base model"
    );
    Ok(())
}

#[test]
fn refuses_a_claim_name_that_kubernetes_would_refuse() -> TestResult {
    let text = format!("{CONFIG}\nmodels_claim = \"Finetune_Models\"\n");

    assert!(
        refusal(&text)?.starts_with("finetune.models_claim: volume claim name `Finetune_Models`")
    );
    Ok(())
}

#[test]
fn refuses_a_relative_artefact_root_when_a_claim_is_mounted_there() -> TestResult {
    let text = format!(
        "{}\nartefact_claim = \"finetune-artefacts\"\n",
        CONFIG.replace("\"/artefacts/finetune/\"", "\"artefacts\"")
    );

    assert_eq!(
        refusal(&text)?,
        "finetune.artefact_root must be an absolute folder such as /artefacts/finetune when artefact_claim is set"
    );
    Ok(())
}

#[test]
fn refuses_a_data_node_that_is_not_a_node_name() -> TestResult {
    let text = format!("{CONFIG}\ndata_node = \"Worker 1\"\n");

    assert!(refusal(&text)?.starts_with("finetune.data_node:"));
    Ok(())
}
