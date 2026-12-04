use std::collections::BTreeMap;
use std::num::NonZeroU32;
use std::time::Duration;

use studio_ports::contract::{Checked, ContractViolation, ensure, expect_failure};

use crate::labels::Labels;
use crate::names::{ImageRef, LabelKey, LabelValue, Namespace, WorkloadName};
use crate::provider::{ComputeError, ComputeProvider};
use crate::workload::{WorkloadKind, WorkloadPhase, WorkloadSpec};

const RUN_LABEL: &str = "studio.reva.edu.in/contract-run";
const MEMORY_MIB: NonZeroU32 = NonZeroU32::MIN.saturating_add(255);
const GRACE: Duration = Duration::from_secs(30);
const DEADLINE: Duration = Duration::from_secs(3600);

#[derive(Debug, Clone)]
pub struct ComputeFixture {
    pub allowed: Namespace,
    pub forbidden: Namespace,
    pub image: ImageRef,
}

pub async fn run(
    provider: &dyn ComputeProvider,
    fixture: &ComputeFixture,
) -> Result<(), ContractViolation> {
    let session = spec(fixture, "contract-session", WorkloadKind::Session, "a")?;
    let job = spec(fixture, "contract-job", WorkloadKind::BatchJob, "b")?;
    nodes_report_consistent_capacity(provider, fixture).await?;
    created_workload_reads_back(provider, &session).await?;
    duplicate_workload_is_refused(provider, &session).await?;
    labels_select_listed_workloads(provider, &session, &job).await?;
    deleting_twice_leaves_workload_gone(provider, &session).await?;
    deleting_twice_leaves_workload_gone(provider, &job).await?;
    foreign_namespace_is_refused(provider, fixture).await
}

async fn nodes_report_consistent_capacity(
    provider: &dyn ComputeProvider,
    fixture: &ComputeFixture,
) -> Result<(), ContractViolation> {
    const CHECK: &str = "nodes_report_consistent_capacity";
    let reading = provider
        .gpu_nodes(std::slice::from_ref(&fixture.allowed))
        .await
        .during(CHECK)?;
    ensure(reading.unread.is_empty(), CHECK, || {
        "the allowed namespace could not be read".to_owned()
    })?;
    let nodes = reading.nodes;
    ensure(!nodes.is_empty(), CHECK, || {
        "no GPU nodes were listed".to_owned()
    })?;
    ensure(
        nodes
            .iter()
            .flat_map(|node| &node.gpus)
            .all(|gpu| gpu.allocatable <= gpu.capacity),
        CHECK,
        || "a GPU resource has more allocatable than capacity".to_owned(),
    )
}

async fn created_workload_reads_back(
    provider: &dyn ComputeProvider,
    spec: &WorkloadSpec,
) -> Result<(), ContractViolation> {
    const CHECK: &str = "created_workload_reads_back";
    let created = provider.create_workload(spec).await.during(CHECK)?;
    ensure(created.spec == *spec, CHECK, || {
        format!("created {:?}, asked for {spec:?}", created.spec)
    })?;
    let read = provider
        .workload(&spec.namespace, &spec.name)
        .await
        .during(CHECK)?;
    ensure(
        read.is_some_and(|workload| {
            workload.spec.labels == spec.labels && workload.spec.kind == spec.kind
        }),
        CHECK,
        || {
            format!(
                "workload `{}` did not read back with its kind and labels",
                spec.name
            )
        },
    )
}

async fn duplicate_workload_is_refused(
    provider: &dyn ComputeProvider,
    spec: &WorkloadSpec,
) -> Result<(), ContractViolation> {
    const CHECK: &str = "duplicate_workload_is_refused";
    expect_failure(
        CHECK,
        provider.create_workload(spec).await,
        "AlreadyExists",
        |error| matches!(error, ComputeError::AlreadyExists { name, .. } if *name == spec.name),
    )
}

async fn labels_select_listed_workloads(
    provider: &dyn ComputeProvider,
    selected: &WorkloadSpec,
    other: &WorkloadSpec,
) -> Result<(), ContractViolation> {
    const CHECK: &str = "labels_select_listed_workloads";
    provider.create_workload(other).await.during(CHECK)?;
    let listed = provider
        .list_workloads(&selected.namespace, &selected.labels)
        .await
        .during(CHECK)?;
    let names: Vec<&WorkloadName> = listed.iter().map(|workload| &workload.spec.name).collect();
    ensure(names == [&selected.name], CHECK, || {
        format!("selecting `{}` listed {names:?}", selected.name)
    })
}

async fn deleting_twice_leaves_workload_gone(
    provider: &dyn ComputeProvider,
    spec: &WorkloadSpec,
) -> Result<(), ContractViolation> {
    const CHECK: &str = "deleting_twice_leaves_workload_gone";
    for _ in 0..2 {
        provider
            .delete_workload(&spec.namespace, &spec.name, GRACE)
            .await
            .during(CHECK)?;
    }
    let read = provider
        .workload(&spec.namespace, &spec.name)
        .await
        .during(CHECK)?;
    ensure(
        read.is_none_or(|workload| workload.phase == WorkloadPhase::Terminating),
        CHECK,
        || format!("workload `{}` is still present after deletion", spec.name),
    )
}

async fn foreign_namespace_is_refused(
    provider: &dyn ComputeProvider,
    fixture: &ComputeFixture,
) -> Result<(), ContractViolation> {
    const CHECK: &str = "foreign_namespace_is_refused";
    let foreign = WorkloadSpec {
        namespace: fixture.forbidden.clone(),
        ..spec(
            fixture,
            "contract-foreign",
            WorkloadKind::Session,
            "foreign",
        )?
    };
    let refused = |error: &ComputeError| matches!(error, ComputeError::NamespaceNotAllowed(namespace) if *namespace == fixture.forbidden);
    expect_failure(
        CHECK,
        provider.create_workload(&foreign).await,
        "NamespaceNotAllowed",
        refused,
    )?;
    expect_failure(
        CHECK,
        provider.workload(&foreign.namespace, &foreign.name).await,
        "NamespaceNotAllowed",
        refused,
    )?;
    expect_failure(
        CHECK,
        provider
            .list_workloads(&foreign.namespace, &Labels::new())
            .await,
        "NamespaceNotAllowed",
        refused,
    )?;
    expect_failure(
        CHECK,
        provider
            .delete_workload(&foreign.namespace, &foreign.name, GRACE)
            .await,
        "NamespaceNotAllowed",
        refused,
    )
}

fn spec(
    fixture: &ComputeFixture,
    name: &str,
    kind: WorkloadKind,
    run: &str,
) -> Result<WorkloadSpec, ContractViolation> {
    const CHECK: &str = "fixture_names_are_valid";
    Ok(WorkloadSpec {
        namespace: fixture.allowed.clone(),
        name: WorkloadName::new(name).during(CHECK)?,
        kind,
        image: fixture.image.clone(),
        command: vec!["sleep".to_owned(), "600".to_owned()],
        labels: Labels::new().with(
            LabelKey::new(RUN_LABEL).during(CHECK)?,
            LabelValue::new(run).during(CHECK)?,
        ),
        gpu: None,
        pinned_node: None,
        memory_mib: MEMORY_MIB,
        env: BTreeMap::from([("CONTRACT_RUN".to_owned(), run.to_owned())]),
        volumes: Vec::new(),
        deadline: Some(DEADLINE),
    })
}
