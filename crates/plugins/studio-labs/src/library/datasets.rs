use std::collections::BTreeSet;
use std::sync::Arc;

use axum::extract::{Path, State};
use axum::{Extension, Json};
use serde::Serialize;
use studio_plugin::{Caller, PluginState};
use studio_ports::datasets::{DatasetImports, DatasetSlug, DeclaredDataset, Imported};
use studio_ports::roster::PersonId;

use crate::library::http::Failure;
use crate::library::manifest::LibraryManifest;
use crate::library::service::{self, LibraryError};
use crate::library::store;

pub(crate) type Imports = Arc<dyn DatasetImports>;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Outcome {
    Added,
    Present,
    Failed,
}

#[derive(Serialize)]
pub(crate) struct DatasetResult {
    lab: String,
    slug: String,
    name: String,
    licence: String,
    outcome: Outcome,
    message: String,
}

#[derive(Serialize)]
pub(crate) struct DatasetResults {
    datasets: Vec<DatasetResult>,
}

fn size_text(bytes: u64) -> String {
    match bytes {
        0..1_000 => format!("{bytes} bytes"),
        1_000..1_000_000 => format!("{}.{} KB", bytes / 1_000, bytes % 1_000 / 100),
        1_000_000..1_000_000_000 => {
            format!("{}.{} MB", bytes / 1_000_000, bytes % 1_000_000 / 100_000)
        }
        _ => format!(
            "{}.{} GB",
            bytes / 1_000_000_000,
            bytes % 1_000_000_000 / 100_000_000
        ),
    }
}

fn person(caller: &Caller) -> PersonId {
    PersonId::from_uuid(caller.user().as_uuid())
}

async fn import_one(
    imports: &dyn DatasetImports,
    by: PersonId,
    lab: &str,
    manifest: &LibraryManifest,
) -> Option<DatasetResult> {
    let dataset = manifest.dataset.as_ref()?;
    let name = &dataset.name;
    let (outcome, message) = match DatasetSlug::new(dataset.library_slug.clone()) {
        Err(error) => (Outcome::Failed, format!("{name} was not added: {error}.")),
        Ok(slug) => {
            let declared = DeclaredDataset {
                slug,
                name: name.clone(),
                source_url: dataset.source_url.clone(),
                licence: dataset.licence.clone(),
                lab: lab.to_owned(),
            };
            match imports.import(by, &declared).await {
                Ok(Imported::Added { files, bytes }) => (
                    Outcome::Added,
                    format!(
                        "Added {name} ({files} {}, {}). Notebooks read it at ~/datasets/{}/.",
                        if files == 1 { "file" } else { "files" },
                        size_text(bytes),
                        dataset.library_slug
                    ),
                ),
                Ok(Imported::AlreadyPresent) => (
                    Outcome::Present,
                    format!("{name} is already in the dataset library, so it was left as it is."),
                ),
                Err(why) => (Outcome::Failed, format!("{name} was not added: {why}.")),
            }
        }
    };
    Some(DatasetResult {
        lab: lab.to_owned(),
        slug: dataset.library_slug.clone(),
        name: name.clone(),
        licence: dataset.licence.clone(),
        outcome,
        message,
    })
}

pub(crate) async fn add_for_lab(
    State(state): State<PluginState>,
    Extension(imports): Extension<Imports>,
    caller: Caller,
    Path((id, version)): Path<(String, u32)>,
) -> Result<Json<DatasetResults>, Failure> {
    let row = service::visible_version(&state, &caller, &id, version).await?;
    let datasets = import_one(
        imports.as_ref(),
        person(&caller),
        &row.library_id,
        &row.manifest.0,
    )
    .await
    .into_iter()
    .collect();
    Ok(Json(DatasetResults { datasets }))
}

pub(crate) async fn add_for_library(
    State(state): State<PluginState>,
    Extension(imports): Extension<Imports>,
    caller: Caller,
) -> Result<Json<DatasetResults>, Failure> {
    let rows = store::latest_versions(state.db.pool())
        .await
        .map_err(LibraryError::from)?;
    let mut seen = BTreeSet::new();
    let mut datasets = Vec::new();
    for row in rows {
        let fresh = row
            .manifest
            .0
            .dataset
            .as_ref()
            .is_some_and(|dataset| seen.insert(dataset.library_slug.clone()));
        if fresh
            && let Some(result) = import_one(
                imports.as_ref(),
                person(&caller),
                &row.library_id,
                &row.manifest.0,
            )
            .await
        {
            datasets.push(result);
        }
    }
    Ok(Json(DatasetResults { datasets }))
}

#[cfg(test)]
mod tests {
    use super::size_text;

    #[test]
    fn sizes_read_like_the_datasets_page() {
        assert_eq!(size_text(512), "512 bytes");
        assert_eq!(size_text(51_497), "51.4 KB");
        assert_eq!(size_text(6_400_000), "6.4 MB");
    }
}
