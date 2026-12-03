use std::error::Error;
use std::fs;
use std::path::{Path, PathBuf};

use studio_booking::settings::BookingConfig;
use studio_clusterops::config::ClusteropsConfig;
use studio_datasets::{DatasetsConfig, Settings as DatasetsSettings};
use studio_finetune::config::FinetuneConfig;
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
    assert_eq!(images.len(), 5);
    for image in images {
        let dockerfile = repository_root()?
            .join("deploy/images")
            .join(&image)
            .join("Dockerfile");
        assert!(dockerfile.is_file(), "{image} has no Dockerfile");
    }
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
