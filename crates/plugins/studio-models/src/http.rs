use std::sync::Arc;

use axum::body::Body;
use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use axum::http::StatusCode;
use axum::{Extension, Json};
use studio_plugin::{Caller, PluginState};
use uuid::Uuid;

use crate::engine;
use crate::error::ModelsError;
use crate::publish;
use crate::service::{self, Desk};
use crate::view::{
    Created, EngineDraft, FileReceived, ModelDetail, ModelList, NewModel, NoteDraft, OffsetQuery,
    RequestDraft, ReviewList, TokenDraft,
};

type Shared = Extension<Arc<Desk>>;
type Answer<T> = Result<T, ModelsError>;

fn body<T>(body: Result<Json<T>, JsonRejection>, what: &str) -> Answer<T> {
    body.map(|Json(body)| body).map_err(|rejection| {
        ModelsError::Invalid(format!(
            "The {what} could not be read: {}",
            rejection.body_text()
        ))
    })
}

fn id(text: &str) -> Answer<Uuid> {
    Uuid::parse_str(text).map_err(|_| ModelsError::NotFound)
}

pub(crate) async fn list(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
) -> Answer<Json<ModelList>> {
    Ok(Json(service::list(&state, &desk, &caller).await?))
}

pub(crate) async fn create(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    draft: Result<Json<NewModel>, JsonRejection>,
) -> Answer<(StatusCode, Json<Created>)> {
    let draft = body(draft, "model")?;
    let id = service::create(&state, &desk, &caller, draft).await?;
    Ok((StatusCode::CREATED, Json(Created { id })))
}

pub(crate) async fn detail(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    Path(model): Path<String>,
) -> Answer<Json<ModelDetail>> {
    Ok(Json(
        service::detail(&state, &desk, &caller, id(&model)?).await?,
    ))
}

pub(crate) async fn delete(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    Path(model): Path<String>,
) -> Answer<StatusCode> {
    service::delete(&state, &desk, &caller, id(&model)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn receive(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    Path((model, path)): Path<(String, String)>,
    Query(query): Query<OffsetQuery>,
    upload: Body,
) -> Answer<Json<FileReceived>> {
    let received = service::receive(
        &state,
        &desk,
        &caller,
        id(&model)?,
        &path,
        query.offset,
        upload,
    )
    .await?;
    Ok(Json(FileReceived { received }))
}

pub(crate) async fn finish(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    Path(model): Path<String>,
) -> Answer<StatusCode> {
    service::finish(&state, &desk, &caller, id(&model)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn retry(
    State(state): State<PluginState>,
    caller: Caller,
    Path(model): Path<String>,
) -> Answer<StatusCode> {
    service::retry(&state, &caller, id(&model)?).await?;
    Ok(StatusCode::ACCEPTED)
}

pub(crate) async fn save_token(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    draft: Result<Json<TokenDraft>, JsonRejection>,
) -> Answer<StatusCode> {
    let draft = body(draft, "token")?;
    service::save_token(&state, &desk, &caller, &draft.token).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn forget_token(Extension(desk): Shared, caller: Caller) -> Answer<StatusCode> {
    service::forget_token(&desk, &caller).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn start_engine(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    Path(model): Path<String>,
    draft: Result<Json<EngineDraft>, JsonRejection>,
) -> Answer<(StatusCode, Json<Created>)> {
    let draft = body(draft, "booking")?;
    let id = engine::start(&state, &desk, &caller, id(&model)?, draft.booking).await?;
    Ok((StatusCode::CREATED, Json(Created { id })))
}

pub(crate) async fn stop_engine(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    Path(engine_id): Path<String>,
) -> Answer<StatusCode> {
    engine::stop(&state, &desk, &caller, id(&engine_id)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn request(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    Path(model): Path<String>,
    draft: Result<Json<RequestDraft>, JsonRejection>,
) -> Answer<(StatusCode, Json<Created>)> {
    let draft = body(draft, "request")?;
    let id = publish::request(&state, &desk, &caller, id(&model)?, draft).await?;
    Ok((StatusCode::CREATED, Json(Created { id })))
}

pub(crate) async fn withdraw(
    State(state): State<PluginState>,
    caller: Caller,
    Path(request): Path<String>,
) -> Answer<StatusCode> {
    publish::withdraw(&state, &caller, id(&request)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn review(
    State(state): State<PluginState>,
    Extension(desk): Shared,
) -> Answer<Json<ReviewList>> {
    Ok(Json(publish::review(&state, &desk).await?))
}

pub(crate) async fn approve(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    Path(request): Path<String>,
) -> Answer<StatusCode> {
    publish::approve(&state, &desk, &caller, id(&request)?).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn decline(
    State(state): State<PluginState>,
    caller: Caller,
    Path(request): Path<String>,
    draft: Result<Json<NoteDraft>, JsonRejection>,
) -> Answer<StatusCode> {
    let draft = body(draft, "note")?;
    publish::decline(&state, &caller, id(&request)?, &draft.note).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn unpublish(
    State(state): State<PluginState>,
    caller: Caller,
    Path(request): Path<String>,
    draft: Result<Json<NoteDraft>, JsonRejection>,
) -> Answer<StatusCode> {
    let draft = body(draft, "note")?;
    publish::unpublish(&state, &caller, id(&request)?, &draft.note).await?;
    Ok(StatusCode::NO_CONTENT)
}
