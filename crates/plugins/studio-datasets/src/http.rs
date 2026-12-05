use std::sync::Arc;

use axum::body::Body;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Redirect, Response};
use axum::{Extension, Json};
use studio_plugin::{Caller, PluginState};
use uuid::Uuid;

use crate::drive::{self, Reply};
use crate::error::DatasetsError;
use crate::preview::Preview;
use crate::service::{self, Desk, Target};
use crate::syncing;
use crate::view::{
    CallbackQuery, ConnectStarted, Created, DatasetDetail, DatasetList, DecisionDraft,
    DetailsDraft, DriveList, FileReceived, FolderQuery, ImportDraft, ImportList, ImportView,
    NewDataset, NewVersion, OneDriveStatus, PreviewQuery, ReasonDraft, RequestCreated, RequestList,
    Storage, StorageDraft, UploadStarted, UsageList, VersionAdded,
};

type Shared = Extension<Arc<Desk>>;
type Answer<T> = Result<T, DatasetsError>;

const RETURN_PAGE: &str = "/datasets";

fn body<T>(body: Result<Json<T>, JsonRejection>, what: &str) -> Answer<T> {
    body.map(|Json(body)| body).map_err(|rejection| {
        DatasetsError::Invalid(format!(
            "The {what} could not be read: {}",
            rejection.body_text()
        ))
    })
}

fn id(text: &str) -> Answer<Uuid> {
    Uuid::parse_str(text).map_err(|_| DatasetsError::NotFound)
}

pub(crate) async fn list(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
) -> Answer<Json<DatasetList>> {
    let datasets = service::list(&state, &desk, &caller).await?;
    let storage = service::storage(&state, &desk, &caller).await?;
    Ok(Json(DatasetList { datasets, storage }))
}

pub(crate) async fn create(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    draft: Result<Json<NewDataset>, JsonRejection>,
) -> Answer<(StatusCode, Json<Created>)> {
    let draft = body(draft, "dataset")?;
    let details = service::checked(draft.details, &caller, &state.policy())?;
    let saved = service::save_upload(
        &state,
        &desk,
        caller.user().as_uuid(),
        draft.upload_id,
        Target::New(&details),
    )
    .await?;
    Ok((
        StatusCode::CREATED,
        Json(Created {
            id: saved.id,
            slug: saved.slug.unwrap_or_default(),
        }),
    ))
}

pub(crate) async fn detail(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    Path(dataset): Path<String>,
) -> Answer<Json<DatasetDetail>> {
    Ok(Json(
        service::detail(&state, &desk, &caller, id(&dataset)?).await?,
    ))
}

pub(crate) async fn update(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    Path(dataset): Path<String>,
    draft: Result<Json<DetailsDraft>, JsonRejection>,
) -> Answer<StatusCode> {
    let dataset = id(&dataset)?;
    service::update(&state, &desk, &caller, dataset, body(draft, "dataset")?).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn delete(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    Path(dataset): Path<String>,
) -> Answer<StatusCode> {
    service::delete(&state, &desk, &caller, id(&dataset)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn add_version(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    Path(dataset): Path<String>,
    draft: Result<Json<NewVersion>, JsonRejection>,
) -> Answer<(StatusCode, Json<VersionAdded>)> {
    let dataset = id(&dataset)?;
    let draft = body(draft, "new version")?;
    let saved = service::save_upload(
        &state,
        &desk,
        caller.user().as_uuid(),
        draft.upload_id,
        Target::Version(dataset),
    )
    .await?;
    Ok((
        StatusCode::CREATED,
        Json(VersionAdded {
            version: saved.version,
        }),
    ))
}

pub(crate) async fn preview(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    Path(dataset): Path<String>,
    Query(query): Query<PreviewQuery>,
) -> Answer<Json<Preview>> {
    Ok(Json(
        service::preview(&state, &desk, &caller, id(&dataset)?, query.version).await?,
    ))
}

pub(crate) async fn image(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    Path((dataset, version, name)): Path<(String, u32, String)>,
) -> Answer<Response> {
    let (content_type, bytes) =
        service::image(&state, &desk, &caller, id(&dataset)?, version, &name).await?;
    Ok((
        [
            (header::CONTENT_TYPE, HeaderValue::from_static(content_type)),
            (
                header::CACHE_CONTROL,
                HeaderValue::from_static("private, max-age=300"),
            ),
            (
                header::CONTENT_SECURITY_POLICY,
                HeaderValue::from_static("default-src 'none'"),
            ),
        ],
        bytes,
    )
        .into_response())
}

pub(crate) async fn add_to_notebook(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    Path(dataset): Path<String>,
) -> Answer<StatusCode> {
    service::set_in_notebook(&state, &desk, &caller, id(&dataset)?, true).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn remove_from_notebook(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    Path(dataset): Path<String>,
) -> Answer<StatusCode> {
    service::set_in_notebook(&state, &desk, &caller, id(&dataset)?, false).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn add_to_aidaptiv(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    Path(dataset): Path<String>,
) -> Answer<StatusCode> {
    service::set_in_aidaptiv(&state, &desk, &caller, id(&dataset)?, true).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn remove_from_aidaptiv(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    Path(dataset): Path<String>,
) -> Answer<StatusCode> {
    service::set_in_aidaptiv(&state, &desk, &caller, id(&dataset)?, false).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn retry_sync(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    Path(dataset): Path<String>,
) -> Answer<StatusCode> {
    service::retry_sync(&state, &desk, &caller, id(&dataset)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn sync_files(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    headers: HeaderMap,
) -> Answer<Response> {
    let token = headers
        .get(header::AUTHORIZATION)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.strip_prefix("Bearer "))
        .ok_or(DatasetsError::NotFound)?;
    let body = syncing::files(&state, &desk, token).await?;
    Ok((
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/x-tar"),
            ),
            (header::CACHE_CONTROL, HeaderValue::from_static("no-store")),
        ],
        body,
    )
        .into_response())
}

pub(crate) async fn hide(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    Path(dataset): Path<String>,
    draft: Result<Json<ReasonDraft>, JsonRejection>,
) -> Answer<StatusCode> {
    let dataset = id(&dataset)?;
    let draft = body(draft, "reason")?;
    service::set_hidden(&state, &desk, &caller, dataset, &draft.reason, true).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn show(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    Path(dataset): Path<String>,
    draft: Result<Json<ReasonDraft>, JsonRejection>,
) -> Answer<StatusCode> {
    let dataset = id(&dataset)?;
    let draft = body(draft, "reason")?;
    service::set_hidden(&state, &desk, &caller, dataset, &draft.reason, false).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn start_upload(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
) -> Answer<(StatusCode, Json<UploadStarted>)> {
    Ok((
        StatusCode::CREATED,
        Json(service::start_upload(&state, &desk, &caller).await?),
    ))
}

pub(crate) async fn receive_file(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    Path((upload, name)): Path<(String, String)>,
    headers: HeaderMap,
    file: Body,
) -> Answer<(StatusCode, Json<FileReceived>)> {
    let declared = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok());
    let bytes =
        service::receive_file(&state, &desk, &caller, id(&upload)?, &name, declared, file).await?;
    Ok((StatusCode::CREATED, Json(FileReceived { bytes })))
}

pub(crate) async fn discard_upload(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    Path(upload): Path<String>,
) -> Answer<StatusCode> {
    service::discard_upload(&state, &desk, &caller, id(&upload)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn storage(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
) -> Answer<Json<Storage>> {
    Ok(Json(service::storage(&state, &desk, &caller).await?))
}

pub(crate) async fn request_storage(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    draft: Result<Json<StorageDraft>, JsonRejection>,
) -> Answer<(StatusCode, Json<RequestCreated>)> {
    let draft = body(draft, "storage request")?;
    let id = service::request_storage(&state, &desk, &caller, draft).await?;
    Ok((StatusCode::CREATED, Json(RequestCreated { id })))
}

pub(crate) async fn requests(State(state): State<PluginState>) -> Answer<Json<RequestList>> {
    Ok(Json(RequestList {
        requests: service::requests(&state).await?,
    }))
}

async fn decide(
    state: &PluginState,
    caller: &Caller,
    request: &str,
    approve: bool,
    draft: Result<Json<DecisionDraft>, JsonRejection>,
) -> Answer<StatusCode> {
    let request = id(request)?;
    let draft = body(draft, "decision")?;
    service::decide(state, caller, request, approve, draft).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn approve(
    State(state): State<PluginState>,
    caller: Caller,
    Path(request): Path<String>,
    draft: Result<Json<DecisionDraft>, JsonRejection>,
) -> Answer<StatusCode> {
    decide(&state, &caller, &request, true, draft).await
}

pub(crate) async fn decline(
    State(state): State<PluginState>,
    caller: Caller,
    Path(request): Path<String>,
    draft: Result<Json<DecisionDraft>, JsonRejection>,
) -> Answer<StatusCode> {
    decide(&state, &caller, &request, false, draft).await
}

pub(crate) async fn usage(
    State(state): State<PluginState>,
    Extension(desk): Shared,
) -> Answer<Json<UsageList>> {
    Ok(Json(service::usage(&state, &desk).await?))
}

pub(crate) async fn onedrive(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
) -> Answer<Json<OneDriveStatus>> {
    Ok(Json(drive::status(&state, &desk, &caller).await?))
}

pub(crate) async fn connect(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
) -> Answer<Json<ConnectStarted>> {
    Ok(Json(ConnectStarted {
        open: drive::connect(&state, &desk, &caller).await?,
    }))
}

pub(crate) async fn callback(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    Query(query): Query<CallbackQuery>,
) -> Redirect {
    let outcome = drive::finish_connect(
        &state,
        &desk,
        &caller,
        Reply {
            code: query.code,
            state: query.state,
            error: query.error,
        },
    )
    .await;
    Redirect::to(&format!("{RETURN_PAGE}?onedrive={}", outcome.as_str()))
}

pub(crate) async fn disconnect(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
) -> Answer<StatusCode> {
    drive::disconnect(&state, &desk, &caller).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn items(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    Query(query): Query<FolderQuery>,
) -> Answer<Json<DriveList>> {
    Ok(Json(DriveList {
        items: drive::items(&state, &desk, &caller, query.folder.as_deref()).await?,
    }))
}

pub(crate) async fn imports(
    State(state): State<PluginState>,
    caller: Caller,
) -> Answer<Json<ImportList>> {
    Ok(Json(ImportList {
        imports: drive::imports(&state, &caller).await?,
    }))
}

pub(crate) async fn start_import(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    draft: Result<Json<ImportDraft>, JsonRejection>,
) -> Answer<(StatusCode, Json<ImportView>)> {
    let draft = body(draft, "import")?;
    Ok((
        StatusCode::ACCEPTED,
        Json(drive::start_import(&state, &desk, &caller, draft).await?),
    ))
}
