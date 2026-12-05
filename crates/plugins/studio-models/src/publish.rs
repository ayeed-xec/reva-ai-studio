use std::collections::HashMap;
use std::time::Duration;

use studio_compute::labels::Labels;
use studio_compute::names::{LabelKey, LabelValue, WorkloadName};
use studio_compute::workload::{ClaimMount, WorkloadKind, WorkloadPhase, WorkloadSpec};
use studio_plugin::{Caller, PluginState};
use studio_ports::inference::Tier;
use studio_ports::value::InvalidValue;
use uuid::Uuid;

use crate::config::PublishTarget;
use crate::domain::{
    self, Audience, MAX_NAME_CHARS, MAX_TEXT_CHARS, ModelState, PRIVATE_PREFIX, RequestState, Step,
};
use crate::error::ModelsError;
use crate::files::check;
use crate::files::shelf::Shelf;
use crate::service::{self, Decision, Desk, unsigned, within};
use crate::store::{self, EntryRow, RequestChange, RequestRow};
use crate::view::{RequestDraft, RequestView, ReviewItem, ReviewList, ServePlan};
use crate::{REVIEW, STUDENT_PUBLISHING};

const COPY_PREFIX: &str = "model-copy-";
const COPY_LABEL: &str = "studio.reva.edu.in/model-copy";
const COPY_DEADLINE: Duration = Duration::from_secs(6 * 60 * 60);
const COPY_GRACE: Duration = Duration::from_secs(30);
const COPY_SCRIPT: &str = "set -eu\nif [ -e \"/target/$MODEL_FOLDER\" ]; then echo \"a model folder named $MODEL_FOLDER is already shared\" >&2; exit 3; fi\nrm -rf \"/target/$MODEL_FOLDER.partial\"\ncp -a /source/. \"/target/$MODEL_FOLDER.partial\"\nmv \"/target/$MODEL_FOLDER.partial\" \"/target/$MODEL_FOLDER\"\n";

fn tier_of(name: &str) -> Option<Tier> {
    match name {
        "student" => Some(Tier::Student),
        "researcher" => Some(Tier::Researcher),
        _ => None,
    }
}

fn audience_text(audience: Audience) -> &'static str {
    match audience {
        Audience::Researchers => "researchers",
        Audience::Everyone => "researchers and students",
    }
}

pub(crate) fn view(desk: &Desk, request: &RequestRow) -> RequestView {
    let serve = (request.state.shared())
        .then(|| desk.settings.target(&request.tier))
        .flatten()
        .map(|target| ServePlan {
            tier: request.tier.clone(),
            model_url: format!("{}/{}", target.serving_root, request.served_name),
            served_name: request.served_name.clone(),
        });
    RequestView {
        id: request.id,
        model_id: request.model_id,
        owner_id: request.owner_id,
        name: request.name.clone(),
        served_name: request.served_name.clone(),
        source: request.source.clone(),
        licence: request.licence.clone(),
        audience: request.audience,
        reason: request.reason.clone(),
        state: request.state,
        tier: request.tier.clone(),
        note: request.note.clone(),
        problem: request.problem.clone(),
        serve,
        tier_gpu_gib: desk
            .settings
            .target(&request.tier)
            .and_then(|target| target.gpu_gib),
        created_at: request.created_at,
        decided_at: request.decided_at,
    }
}

fn embedding_name(architecture: Option<&str>, served_name: String) -> String {
    if check::is_embedding(architecture) && !served_name.contains("embed") {
        format!("{served_name}-embed")
    } else {
        served_name
    }
}

fn copy_name(request: Uuid) -> Result<WorkloadName, InvalidValue> {
    WorkloadName::new(format!("{COPY_PREFIX}{}", request.simple()))
}

pub(crate) fn copy_spec(
    desk: &Desk,
    request: &RequestRow,
    target: &PublishTarget,
) -> Result<WorkloadSpec, InvalidValue> {
    let settings = &desk.settings;
    let labels = Labels::new().with(
        LabelKey::new(COPY_LABEL)?,
        LabelValue::new(request.id.to_string())?,
    );
    Ok(WorkloadSpec {
        namespace: settings.namespace.clone(),
        name: copy_name(request.id)?,
        kind: WorkloadKind::BatchJob,
        image: settings.copy_image.clone(),
        command: vec!["sh".to_owned(), "-c".to_owned(), COPY_SCRIPT.to_owned()],
        labels,
        gpu: None,
        pinned_node: Some(target.node.clone()),
        memory_mib: settings.copy_memory_mib,
        env: [("MODEL_FOLDER".to_owned(), request.served_name.clone())]
            .into_iter()
            .collect(),
        volumes: vec![
            ClaimMount {
                claim: settings.claim.clone(),
                mount_path: "/source".to_owned(),
                sub_path: Some(Shelf::sub_path(request.owner_id, request.model_id)),
                read_only: true,
            },
            ClaimMount {
                claim: target.claim.clone(),
                mount_path: "/target".to_owned(),
                sub_path: None,
                read_only: false,
            },
        ],
        deadline: Some(COPY_DEADLINE),
    })
}

pub(crate) async fn request(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
    model: Uuid,
    draft: RequestDraft,
) -> Result<Uuid, ModelsError> {
    let entry = service::owned(state, caller, model).await?;
    if entry.state != ModelState::Ready {
        return Err(ModelsError::Refused(
            "Only a model that passed its checks can be shared.".to_owned(),
        ));
    }
    let invalid = ModelsError::Invalid;
    let name =
        domain::plain_text("shared name", &draft.name, MAX_NAME_CHARS, true).map_err(invalid)?;
    let source =
        domain::plain_text("source", &draft.source, MAX_TEXT_CHARS, true).map_err(invalid)?;
    let licence =
        domain::plain_text("licence", &draft.licence, MAX_NAME_CHARS, true).map_err(invalid)?;
    let reason =
        domain::plain_text("reason", &draft.reason, MAX_TEXT_CHARS, true).map_err(invalid)?;
    let served_name = domain::slug(&name)
        .filter(|slug| !slug.starts_with(PRIVATE_PREFIX.trim_end_matches('/')))
        .ok_or_else(|| {
            ModelsError::Invalid(
                "Give the shared model a name with letters or numbers, such as qwen-tutor."
                    .to_owned(),
            )
        })?;
    let served_name = embedding_name(entry.architecture.as_deref(), served_name);
    if draft.audience == Audience::Everyone
        && !state.policy().flag(&STUDENT_PUBLISHING)
        && !caller.holds(REVIEW)
    {
        return Err(ModelsError::NotAllowed(
            "Sharing your own models with students is switched off. Ask to share it with researchers instead."
                .to_owned(),
        ));
    }
    let tier = draft.audience.tier();
    if desk.settings.target(tier).is_none() {
        return Err(ModelsError::Refused(format!(
            "Sharing models with {} is not set up yet. Ask an administrator.",
            audience_text(draft.audience)
        )));
    }
    if let Some(tier) = tier_of(tier) {
        let served = within(desk.inference.models(tier)).await?;
        if served.iter().any(|model| model.id.as_str() == served_name) {
            return Err(ModelsError::Refused(format!(
                "A shared model is already called {served_name}. Choose another name."
            )));
        }
    }
    let now = state.clock.now();
    let row = RequestRow {
        id: Uuid::now_v7(),
        model_id: entry.id,
        owner_id: entry.owner_id,
        name,
        served_name,
        source,
        licence,
        audience: draft.audience,
        reason,
        state: RequestState::Waiting,
        tier: tier.to_owned(),
        note: None,
        problem: None,
        decided_at: None,
        created_at: now,
    };
    if let Err(error) = store::insert_request(state.db.pool(), &row).await {
        return Err(if store::violates(&error, store::ONE_OPEN_PER_MODEL) {
            ModelsError::Refused(
                "This model already has a sharing request. Withdraw it to ask again.".to_owned(),
            )
        } else if store::violates(&error, store::ONE_SERVED_NAME) {
            ModelsError::Refused(format!(
                "Another request already uses the name {}. Choose another name.",
                row.served_name
            ))
        } else {
            error.into()
        });
    }
    service::record(
        state,
        entry.id,
        Some(row.id),
        Some(entry.owner_id),
        "requested",
        &format!(
            "Asked to share the model with {} as {}.",
            audience_text(row.audience),
            row.served_name
        ),
    )
    .await?;
    Ok(row.id)
}

async fn change(
    state: &PluginState,
    request: &RequestRow,
    step: Step,
    change: RequestChange<'_>,
) -> Result<RequestState, ModelsError> {
    let to = request.state.after(step).ok_or_else(|| {
        ModelsError::Refused(format!(
            "This request is {} and cannot be changed that way.",
            state_text(request.state)
        ))
    })?;
    let changed = store::change_request(
        state.db.pool(),
        request.id,
        &RequestChange {
            from: request.state,
            to,
            ..change
        },
    )
    .await?;
    if !changed {
        return Err(ModelsError::Refused(
            "Someone else changed this request just now. Reload the page.".to_owned(),
        ));
    }
    Ok(to)
}

fn state_text(state: RequestState) -> &'static str {
    match state {
        RequestState::Waiting => "waiting for a decision",
        RequestState::Copying => "being copied",
        RequestState::Approved => "approved",
        RequestState::Published => "published",
        RequestState::Declined => "declined",
        RequestState::Withdrawn => "withdrawn",
        RequestState::Unpublished => "no longer shared",
    }
}

fn plain_change(at: time::OffsetDateTime) -> RequestChange<'static> {
    RequestChange {
        from: RequestState::Waiting,
        to: RequestState::Waiting,
        note: None,
        problem: None,
        copy_workload: None,
        decided_by: None,
        at,
    }
}

pub(crate) async fn withdraw(
    state: &PluginState,
    caller: &Caller,
    request: Uuid,
) -> Result<(), ModelsError> {
    let row = store::request(state.db.pool(), request)
        .await?
        .filter(|row| row.owner_id == caller.user().as_uuid())
        .ok_or(ModelsError::NotFound)?;
    change(state, &row, Step::Withdraw, plain_change(state.clock.now())).await?;
    service::record(
        state,
        row.model_id,
        Some(row.id),
        Some(row.owner_id),
        "withdrawn",
        "Withdrew the sharing request.",
    )
    .await
}

async fn reviewed(state: &PluginState, request: Uuid) -> Result<RequestRow, ModelsError> {
    store::request(state.db.pool(), request)
        .await?
        .ok_or(ModelsError::NotFound)
}

pub(crate) async fn approve(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
    request: Uuid,
) -> Result<(), ModelsError> {
    let row = reviewed(state, request).await?;
    if row.state != RequestState::Waiting {
        return Err(ModelsError::Refused(format!(
            "This request is {} and cannot be approved now.",
            state_text(row.state)
        )));
    }
    let entry = store::entry(state.db.pool(), row.model_id)
        .await?
        .filter(|entry| entry.state == ModelState::Ready)
        .ok_or_else(|| ModelsError::Refused("The model is no longer ready to share.".to_owned()))?;
    let target = desk.settings.target(&row.tier).ok_or_else(|| {
        ModelsError::Refused(format!(
            "No shared model folder is set up for the {} tier in the server configuration file (ask IT to change it).",
            row.tier
        ))
    })?;
    let spec =
        copy_spec(desk, &row, target).map_err(|error| ModelsError::Invalid(error.to_string()))?;
    within(desk.compute.create_workload(&spec)).await?;
    let now = state.clock.now();
    let workload = spec.name.to_string();
    let changed = change(
        state,
        &row,
        Step::Approve,
        RequestChange {
            copy_workload: Some(&workload),
            decided_by: Some(caller.user().as_uuid()),
            ..plain_change(now)
        },
    )
    .await;
    if let Err(error) = changed {
        let _ = within(
            desk.compute
                .delete_workload(&spec.namespace, &spec.name, COPY_GRACE),
        )
        .await;
        return Err(error);
    }
    service::record(
        state,
        row.model_id,
        Some(row.id),
        Some(caller.user().as_uuid()),
        "approved",
        &format!(
            "An administrator approved sharing it as {}. Copying {} of files to the shared models folder.",
            row.served_name,
            crate::files::check::size_text(unsigned(entry.bytes))
        ),
    )
    .await?;
    service::notify(
        state,
        Decision {
            owner: row.owner_id,
            reference: row.id,
            model: &row.name,
            verdict: "approved",
            detail: format!(
                "It will be available to {} as {} once an administrator turns it on.",
                audience_text(row.audience),
                row.served_name
            ),
        },
    );
    Ok(())
}

pub(crate) async fn decline(
    state: &PluginState,
    caller: &Caller,
    request: Uuid,
    note: &str,
) -> Result<(), ModelsError> {
    let note = domain::plain_text("reason for declining", note, MAX_TEXT_CHARS, true)
        .map_err(ModelsError::Invalid)?;
    let row = reviewed(state, request).await?;
    change(
        state,
        &row,
        Step::Decline,
        RequestChange {
            note: Some(&note),
            decided_by: Some(caller.user().as_uuid()),
            ..plain_change(state.clock.now())
        },
    )
    .await?;
    service::record(
        state,
        row.model_id,
        Some(row.id),
        Some(caller.user().as_uuid()),
        "declined",
        &format!("An administrator declined sharing it: {note}"),
    )
    .await?;
    service::notify(
        state,
        Decision {
            owner: row.owner_id,
            reference: row.id,
            model: &row.name,
            verdict: "declined",
            detail: format!("The administrator wrote: {note}"),
        },
    );
    Ok(())
}

pub(crate) async fn unpublish(
    state: &PluginState,
    caller: &Caller,
    request: Uuid,
    note: &str,
) -> Result<(), ModelsError> {
    let note =
        domain::plain_text("reason", note, MAX_TEXT_CHARS, true).map_err(ModelsError::Invalid)?;
    let row = reviewed(state, request).await?;
    change(
        state,
        &row,
        Step::Unpublish,
        RequestChange {
            note: Some(&note),
            decided_by: Some(caller.user().as_uuid()),
            ..plain_change(state.clock.now())
        },
    )
    .await?;
    service::record(
        state,
        row.model_id,
        Some(row.id),
        Some(caller.user().as_uuid()),
        "unpublished",
        &format!("An administrator stopped sharing it: {note}"),
    )
    .await?;
    service::notify(
        state,
        Decision {
            owner: row.owner_id,
            reference: row.id,
            model: &row.name,
            verdict: "no longer shared",
            detail: format!("The administrator wrote: {note}"),
        },
    );
    Ok(())
}

pub(crate) async fn observed(state: &PluginState, desk: &Desk, row: RequestRow) -> RequestRow {
    match observe(state, desk, row.clone()).await {
        Ok(observed) => observed,
        Err(error) => {
            tracing::warn!(%error, request = %row.id, "a model request could not be checked");
            row
        }
    }
}

async fn observe(
    state: &PluginState,
    desk: &Desk,
    row: RequestRow,
) -> Result<RequestRow, ModelsError> {
    match row.state {
        RequestState::Copying => observe_copy(state, desk, row).await,
        RequestState::Approved => observe_serving(state, desk, row).await,
        _ => Ok(row),
    }
}

async fn observe_copy(
    state: &PluginState,
    desk: &Desk,
    row: RequestRow,
) -> Result<RequestRow, ModelsError> {
    let name = copy_name(row.id).map_err(|error| ModelsError::Invalid(error.to_string()))?;
    let namespace = &desk.settings.namespace;
    let workload = within(desk.compute.workload(namespace, &name)).await?;
    let (step, problem) = match workload.map(|workload| workload.phase) {
        Some(WorkloadPhase::Succeeded) => (Step::CopyDone, None),
        Some(WorkloadPhase::Failed(reason)) => (
            Step::CopyFailed,
            Some(format!("Copying the files failed: {reason}")),
        ),
        None => (
            Step::CopyFailed,
            Some("The copy job is gone from the cluster. Approve again to retry.".to_owned()),
        ),
        Some(_) => return Ok(row),
    };
    let now = state.clock.now();
    let to = change(
        state,
        &row,
        step,
        RequestChange {
            problem: problem.as_deref(),
            ..plain_change(now)
        },
    )
    .await?;
    let _ = within(desk.compute.delete_workload(namespace, &name, COPY_GRACE)).await;
    let detail = match &problem {
        Some(problem) => problem.clone(),
        None => format!(
            "Copied the files. An administrator can now turn on {} for the {} tier in the cluster console.",
            row.served_name, row.tier
        ),
    };
    service::record(state, row.model_id, Some(row.id), None, "copied", &detail).await?;
    Ok(RequestRow {
        state: to,
        problem,
        ..row
    })
}

async fn observe_serving(
    state: &PluginState,
    desk: &Desk,
    row: RequestRow,
) -> Result<RequestRow, ModelsError> {
    let Some(tier) = tier_of(&row.tier) else {
        return Ok(row);
    };
    let Ok(served) = within(desk.inference.models(tier)).await else {
        return Ok(row);
    };
    if !served
        .iter()
        .any(|model| model.id.as_str() == row.served_name)
    {
        return Ok(row);
    }
    let to = change(state, &row, Step::Served, plain_change(state.clock.now())).await?;
    service::record(
        state,
        row.model_id,
        Some(row.id),
        None,
        "published",
        &format!(
            "{} is now served on the {} tier.",
            row.served_name, row.tier
        ),
    )
    .await?;
    Ok(RequestRow { state: to, ..row })
}

fn review_item(
    desk: &Desk,
    request: &RequestRow,
    entry: Option<&EntryRow>,
    person: String,
) -> ReviewItem {
    ReviewItem {
        request: view(desk, request),
        person,
        bytes: entry.map_or(0, |entry| unsigned(entry.bytes)),
        architecture: entry.and_then(|entry| entry.architecture.clone()),
        gpu_gib: entry
            .and_then(|entry| entry.gpu_gib)
            .and_then(|gib| u32::try_from(gib).ok()),
        embedding: entry.is_some_and(|entry| check::is_embedding(entry.architecture.as_deref())),
        repository: entry.and_then(|entry| entry.repository.clone()),
    }
}

pub(crate) async fn review(state: &PluginState, desk: &Desk) -> Result<ReviewList, ModelsError> {
    let names: HashMap<Uuid, String> = studio_auth::service::users(state.db.pool())
        .await?
        .into_iter()
        .map(|user| (user.id.as_uuid(), user.display_name))
        .collect();
    let mut requests = Vec::new();
    for row in store::requests_to_review(state.db.pool()).await? {
        let row = observed(state, desk, row).await;
        let entry = store::entry(state.db.pool(), row.model_id).await?;
        let person = names
            .get(&row.owner_id)
            .cloned()
            .unwrap_or_else(|| "A former member".to_owned());
        requests.push(review_item(desk, &row, entry.as_ref(), person));
    }
    Ok(ReviewList { requests })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_embedding_model_is_shared_under_a_name_the_gateway_lists_as_embedding() {
        assert_eq!(
            embedding_name(Some("BertModel"), "bge-small".to_owned()),
            "bge-small-embed"
        );
        assert_eq!(
            embedding_name(Some("XLMRobertaModel"), "multi-embed".to_owned()),
            "multi-embed"
        );
        assert_eq!(
            embedding_name(Some("LlamaForCausalLM"), "tutor".to_owned()),
            "tutor"
        );
    }
}
