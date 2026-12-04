use std::sync::Arc;

use axum::extract::rejection::JsonRejection;
use axum::extract::{Path, Query, State};
use axum::http::{HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::{Extension, Json};
use studio_plugin::{Caller, PluginState};
use uuid::Uuid;

use crate::account::{self, Desk};
use crate::error::KaggleError;
use crate::imports;
use crate::runs;
use crate::view::{
    AccountView, ConnectDraft, ImportDraft, ImportList, ImportView, OutputList, RunDraft, RunList,
    RunView, RunsQuery, SearchList, SearchQuery,
};

type Shared = Extension<Arc<Desk>>;
type Answer<T> = Result<T, KaggleError>;

fn body<T>(body: Result<Json<T>, JsonRejection>, what: &str) -> Answer<T> {
    body.map(|Json(body)| body).map_err(|rejection| {
        KaggleError::Invalid(format!(
            "The {what} could not be read: {}",
            rejection.body_text()
        ))
    })
}

fn id(text: &str) -> Answer<Uuid> {
    Uuid::parse_str(text)
        .map_err(|_| KaggleError::NotFound("There is no Kaggle run with that id.".to_owned()))
}

pub(crate) async fn account(
    State(state): State<PluginState>,
    caller: Caller,
) -> Answer<Json<AccountView>> {
    Ok(Json(account::status(&state, &caller).await?))
}

pub(crate) async fn connect(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    draft: Result<Json<ConnectDraft>, JsonRejection>,
) -> Answer<Json<AccountView>> {
    let draft = body(draft, "Kaggle username and key")?;
    Ok(Json(account::connect(&state, &desk, &caller, draft).await?))
}

pub(crate) async fn disconnect(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
) -> Answer<StatusCode> {
    account::disconnect(&state, &desk, &caller).await?;
    Ok(StatusCode::NO_CONTENT)
}

pub(crate) async fn search(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    Query(query): Query<SearchQuery>,
) -> Answer<Json<SearchList>> {
    Ok(Json(imports::search(&state, &desk, &caller, query).await?))
}

pub(crate) async fn imports(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
) -> Answer<Json<ImportList>> {
    Ok(Json(ImportList {
        imports: imports::imports(&state, &desk, &caller).await?,
    }))
}

pub(crate) async fn start_import(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    draft: Result<Json<ImportDraft>, JsonRejection>,
) -> Answer<(StatusCode, Json<ImportView>)> {
    let draft = body(draft, "import")?;
    let started = imports::start(&state, &desk, &caller, draft).await?;
    Ok((StatusCode::ACCEPTED, Json(started)))
}

pub(crate) async fn runs(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    Query(query): Query<RunsQuery>,
) -> Answer<Json<RunList>> {
    Ok(Json(RunList {
        runs: runs::list(&state, &desk, &caller, query.lab).await?,
    }))
}

pub(crate) async fn start_run(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    draft: Result<Json<RunDraft>, JsonRejection>,
) -> Answer<(StatusCode, Json<RunView>)> {
    let draft = body(draft, "run")?;
    let started = runs::start(&state, &desk, &caller, draft).await?;
    Ok((StatusCode::CREATED, Json(started)))
}

pub(crate) async fn run(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    Path(run): Path<String>,
) -> Answer<Json<RunView>> {
    Ok(Json(runs::detail(&state, &desk, &caller, id(&run)?).await?))
}

pub(crate) async fn pull(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    Path(run): Path<String>,
) -> Answer<(StatusCode, Json<RunView>)> {
    let pulled = runs::pull(&state, &desk, &caller, id(&run)?).await?;
    Ok((StatusCode::ACCEPTED, Json(pulled)))
}

pub(crate) async fn outputs(
    State(state): State<PluginState>,
    caller: Caller,
    Path(run): Path<String>,
) -> Answer<Json<OutputList>> {
    Ok(Json(runs::outputs(&state, &caller, id(&run)?).await?))
}

fn download_name(path: &str) -> String {
    let name = path.rsplit('/').next().unwrap_or(path);
    let plain: String = name
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() || matches!(character, '.' | '-' | '_') {
                character
            } else {
                '_'
            }
        })
        .collect();
    if plain.is_empty() {
        "output".to_owned()
    } else {
        plain
    }
}

pub(crate) async fn output_file(
    State(state): State<PluginState>,
    Extension(desk): Shared,
    caller: Caller,
    Path((run, path)): Path<(String, String)>,
) -> Answer<Response> {
    let bytes = runs::output_file(&state, &desk, &caller, id(&run)?, &path).await?;
    let disposition = HeaderValue::from_str(&format!(
        "attachment; filename=\"{}\"",
        download_name(&path)
    ))
    .unwrap_or_else(|_| HeaderValue::from_static("attachment"));
    Ok((
        [
            (
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/octet-stream"),
            ),
            (header::CONTENT_DISPOSITION, disposition),
            (
                header::X_CONTENT_TYPE_OPTIONS,
                HeaderValue::from_static("nosniff"),
            ),
        ],
        bytes,
    )
        .into_response())
}

#[cfg(test)]
mod tests {
    use super::download_name;

    #[test]
    fn download_names_are_plain() {
        assert_eq!(download_name("model/w eights\".pt"), "w_eights_.pt");
        assert_eq!(download_name("a/"), "output");
    }
}
