use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use studio_booking::settings::BookingConfig;
use studio_clusterops::config::ClusteropsConfig;
use studio_datasets::{DatasetsConfig, Settings as DatasetsSettings};
use studio_finetune::config::FinetuneConfig;
use studio_models::{ModelsConfig, Settings as ModelsSettings};
use studio_queue::config::QueueConfig;

type TestResult = Result<(), Box<dyn Error>>;

const IMAGE_PREFIX: &str = "reva-";

fn repository_root() -> Result<PathBuf, Box<dyn Error>> {
    Ok(Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()?)
}

fn example() -> Result<String, Box<dyn Error>> {
    Ok(fs::read_to_string(
        repository_root()?.join("deploy/rivo/studio.toml.example"),
    )?)
}

fn named_images(text: &str) -> Vec<String> {
    text.split('"')
        .filter_map(|quoted| quoted.strip_prefix("ghcr.io/"))
        .filter_map(|reference| reference.split_once('/'))
        .filter_map(|(_, image)| image.strip_prefix(IMAGE_PREFIX))
        .filter_map(|image| image.split(':').next())
        .map(str::to_owned)
        .collect()
}

#[test]
fn every_image_the_example_config_names_has_a_dockerfile() -> TestResult {
    let images = named_images(&example()?);
    assert_eq!(images.len(), 6);
    for image in images {
        let dockerfile = repository_root()?
            .join("deploy/images")
            .join(&image)
            .join("Dockerfile");
        assert!(dockerfile.is_file(), "{image} has no Dockerfile");
    }
    Ok(())
}

fn image_references(text: &str) -> Vec<String> {
    text.split(['"', ' ', '\n'])
        .filter(|word| word.starts_with("ghcr.io/"))
        .map(str::to_owned)
        .collect()
}

fn pinned_by_digest(reference: &str) -> bool {
    reference.split_once("@sha256:").is_some_and(|(_, digest)| {
        digest.len() == 64
            && digest
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
    })
}

#[test]
fn every_studio_image_in_the_example_config_and_the_prepare_job_is_pinned_by_digest() -> TestResult
{
    let prepare =
        fs::read_to_string(repository_root()?.join("deploy/cluster/storage/prepare-claims.yaml"))?;
    let config = image_references(&example()?);
    let job = image_references(&prepare);
    assert_eq!(config.len(), 6);
    assert_eq!(job.len(), 1);
    for reference in config.iter().chain(&job) {
        assert!(
            pinned_by_digest(reference),
            "{reference} is not pinned by digest"
        );
    }
    Ok(())
}

#[test]
fn every_github_action_is_pinned_to_a_commit() -> TestResult {
    let workflows = repository_root()?.join(".github/workflows");
    let mut checked = 0;
    for entry in fs::read_dir(workflows)? {
        let text = fs::read_to_string(entry?.path())?;
        for line in text.lines() {
            let Some(action) = line.trim().trim_start_matches("- ").strip_prefix("uses: ") else {
                continue;
            };
            let commit = action.split_once('@').map(|(_, commit)| commit);
            assert!(
                commit.is_some_and(|commit| commit.len() == 40
                    && commit
                        .bytes()
                        .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))),
                "{action} is not pinned to a commit"
            );
            checked += 1;
        }
    }
    assert!(checked > 0);
    Ok(())
}

#[test]
fn the_example_clusterops_section_is_a_valid_clusterops_config() -> TestResult {
    let table: toml::Table = example()?.parse()?;
    let section = table
        .get("clusterops")
        .ok_or("the example has no [clusterops] section")?
        .clone();
    let config: ClusteropsConfig = section.try_into()?;
    assert!(config.serving.helper_image.starts_with("ghcr.io/"));
    Ok(())
}

#[test]
fn the_example_gpu_sections_are_valid_settings() -> TestResult {
    let table: toml::Table = example()?.parse()?;
    let section = |name: &str| {
        table
            .get(name)
            .cloned()
            .ok_or_else(|| format!("the example has no [{name}] section"))
    };
    let booking: BookingConfig = section("booking")?.try_into()?;
    let finetune: FinetuneConfig = section("finetune")?.try_into()?;
    let queue: QueueConfig = section("queue")?.try_into()?;
    studio_booking::settings::Settings::try_from(booking)?;
    studio_finetune::config::Settings::try_from(finetune)?;
    studio_queue::config::Settings::try_from(queue)?;
    Ok(())
}

#[test]
fn the_example_datasets_section_is_a_valid_datasets_config() -> TestResult {
    let table: toml::Table = example()?.parse()?;
    let section = table
        .get("datasets")
        .ok_or("the example has no [datasets] section")?
        .clone();
    let config: DatasetsConfig = section.try_into()?;
    assert_eq!(config.claim.as_deref(), Some("studio-datasets"));
    assert_eq!(config.student_quota_gib.get(), 2);
    assert_eq!(config.researcher_quota_gib.get(), 50);
    assert!(config.onedrive.is_some());
    DatasetsSettings::try_from(config)?;
    Ok(())
}

fn workload_namespaces(table: &toml::Table) -> Vec<String> {
    let text = |value: Option<&toml::Value>| value.and_then(toml::Value::as_str).map(str::to_owned);
    let mut namespaces: Vec<String> = table
        .get("compute")
        .and_then(|compute| compute.get("namespaces"))
        .and_then(toml::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(toml::Value::as_str)
        .map(str::to_owned)
        .collect();
    namespaces.extend(text(
        table
            .get("booking")
            .and_then(|booking| booking.get("sessions"))
            .and_then(|sessions| sessions.get("namespace")),
    ));
    for section in ["finetune", "queue"] {
        namespaces.extend(text(
            table
                .get(section)
                .and_then(|section| section.get("namespace")),
        ));
    }
    namespaces.sort();
    namespaces.dedup();
    namespaces
}

fn denies_everything_by_default(document: &str, namespace: &str) -> bool {
    let lines: Vec<&str> = document.lines().map(str::trim).collect();
    lines.contains(&"kind: NetworkPolicy")
        && lines.contains(&format!("namespace: {namespace}").as_str())
        && lines.contains(&"podSelector: {}")
        && lines.contains(&"- Ingress")
        && lines.contains(&"- Egress")
        && !lines
            .iter()
            .any(|line| *line == "ingress:" || *line == "egress:")
}

#[test]
fn every_namespace_the_example_config_runs_code_in_denies_traffic_by_default() -> TestResult {
    let table: toml::Table = example()?.parse()?;
    let namespaces = workload_namespaces(&table);
    assert_ne!(namespaces.len(), 0);
    let mut documents = Vec::new();
    for entry in fs::read_dir(repository_root()?.join("deploy/cluster"))? {
        let path = entry?.path();
        if path
            .extension()
            .is_some_and(|extension| extension == "yaml")
        {
            let text = fs::read_to_string(&path)?;
            documents.extend(text.split("\n---\n").map(str::to_owned));
        }
    }
    for namespace in namespaces {
        assert!(
            documents
                .iter()
                .any(|document| denies_everything_by_default(document, &namespace)),
            "deploy/cluster has no default-deny NetworkPolicy for {namespace}"
        );
    }
    Ok(())
}

#[test]
fn the_finetune_policy_lets_sessions_in_only_from_the_proxy() -> TestResult {
    let text =
        fs::read_to_string(repository_root()?.join("deploy/cluster/finetune-networkpolicy.yaml"))?;
    let sessions = text
        .split("\n---\n")
        .find(|document| document.contains("name: sessions-from-the-proxy-only"))
        .ok_or("the session ingress policy is missing")?;
    assert!(sessions.contains("operator: DoesNotExist"));
    assert!(!sessions.contains("podSelector: {}"));
    let froms = sessions.matches("- from:").count();
    assert_eq!(froms, 1);
    assert!(!text.contains("cidr: 0.0.0.0/0\n      ports"));
    assert!(text.contains("- 10.0.0.0/8"));
    Ok(())
}

#[test]
fn the_example_models_section_is_a_valid_models_config() -> TestResult {
    let table: toml::Table = example()?.parse()?;
    let section = table
        .get("models")
        .ok_or("the example has no [models] section")?
        .clone();
    let config: ModelsConfig = section.try_into()?;
    assert_eq!(config.claim, "researcher-models");
    assert_eq!(config.publish.len(), 1);
    ModelsSettings::try_from(config)?;
    Ok(())
}

#[test]
fn private_models_take_traffic_only_from_the_studio_host() -> TestResult {
    let text =
        fs::read_to_string(repository_root()?.join("deploy/cluster/finetune-networkpolicy.yaml"))?;
    let policy = text
        .split("\n---\n")
        .find(|document| document.contains("name: private-models-from-the-studio-only"))
        .ok_or("the private model ingress policy is missing")?;
    assert!(policy.contains("key: studio.reva.edu.in/private-model"));
    assert_eq!(policy.matches("- from:").count(), 1);
    assert!(policy.contains("cidr: 192.0.2.10/32"));
    assert!(policy.contains("port: 8000"));
    Ok(())
}
