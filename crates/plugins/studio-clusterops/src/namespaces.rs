use std::sync::Arc;

use axum::{Extension, Json};
use serde::Serialize;
use studio_cluster::kubernetes::Kind;

use crate::config::Console;
use crate::error::ConsoleFailure;
use crate::objects::{Namespace, Pod};
use crate::troubleshoot::{Health, diagnose};

#[derive(Debug, Serialize)]
pub(crate) struct Space {
    name: String,
    watched: bool,
    programs: usize,
    in_trouble: usize,
    gpus_in_use: u32,
}

#[derive(Debug, Serialize)]
pub(crate) struct SpaceList {
    spaces: Vec<Space>,
}

pub(crate) async fn spaces(
    Extension(console): Extension<Arc<Console>>,
) -> Result<Json<SpaceList>, ConsoleFailure> {
    let namespaces: Vec<Namespace> = console.cluster.list(Kind::NAMESPACES, None, &[]).await?;
    let pods: Vec<Pod> = console.cluster.list(Kind::PODS, None, &[]).await?;
    let spaces = namespaces
        .into_iter()
        .map(|namespace| {
            let name = namespace.metadata.name;
            let here: Vec<&Pod> = pods
                .iter()
                .filter(|pod| pod.metadata.namespace == name && !pod.is_finished())
                .collect();
            Space {
                watched: console.watches(&name),
                programs: here.len(),
                in_trouble: here
                    .iter()
                    .filter(|pod| {
                        matches!(
                            diagnose(pod).health,
                            Health::Crashing | Health::CannotStart | Health::Failed
                        )
                    })
                    .count(),
                gpus_in_use: here
                    .iter()
                    .flat_map(|pod| {
                        console
                            .gpu_resources
                            .iter()
                            .map(|resource| pod.wants(resource))
                    })
                    .fold(0, u32::saturating_add),
                name,
            }
        })
        .collect();
    Ok(Json(SpaceList { spaces }))
}
