use axum::Json;
use axum::extract::{Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use serde::Deserialize;
use serde_json::{Value, json};
use studio_plugin::{Caller, Permission, Problem, Routes};
use uuid::Uuid;

use crate::addons;
use crate::domain::InstallationView;
use crate::error::ExtensionError;
use crate::service::ManifestSource;
use crate::{ADMIN_CONFIGURE, Extensions};

pub fn routes() -> Routes<Extensions> {
    Routes::new()
        .route("/installations", ADMIN_CONFIGURE, get(list).post(install))
        .route(
            "/installations/{installation_id}",
            ADMIN_CONFIGURE,
            delete(remove),
        )
        .route(
            "/installations/{installation_id}/approval",
            ADMIN_CONFIGURE,
            post(approve),
        )
        .route(
            "/installations/{installation_id}/turn-off",
            ADMIN_CONFIGURE,
            post(turn_off),
        )
        .route(
            "/installations/{installation_id}/turn-on",
            ADMIN_CONFIGURE,
            post(turn_on),
        )
        .route(
            "/installations/{installation_id}/calls",
            ADMIN_CONFIGURE,
            get(calls),
        )
        .route(
            "/faculty-installations",
            Permission::ADDONS_INSTALL,
            post(addons::faculty_install),
        )
        .route("/pages", Permission::SHELL_NAVIGATE, get(pages))
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InstallRequest {
    manifest_url: Option<String>,
    manifest: Option<Value>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ApprovalRequest {
    permissions: Vec<String>,
}

async fn list(State(extensions): State<Extensions>) -> Result<Json<Value>, ExtensionError> {
    let installations: Vec<InstallationView> = extensions
        .installations()
        .await?
        .iter()
        .map(InstallationView::from)
        .collect();
    Ok(Json(json!({ "installations": installations })))
}

async fn install(
    State(extensions): State<Extensions>,
    caller: Caller,
    Json(request): Json<InstallRequest>,
) -> Result<Response, ExtensionError> {
    let source = match (request.manifest_url, request.manifest) {
        (Some(address), None) => ManifestSource::Address(address),
        (None, Some(document)) => ManifestSource::Document(document),
        _ => {
            return Ok(Problem::new(
                StatusCode::BAD_REQUEST,
                "invalid_body",
                "Give either the add-on's address or its plugin.json, not both.",
            )
            .into_response());
        }
    };
    let installation = extensions.install(caller.user(), source).await?;
    Ok((
        StatusCode::CREATED,
        Json(InstallationView::from(&installation)),
    )
        .into_response())
}

async fn approve(
    State(extensions): State<Extensions>,
    caller: Caller,
    Path(id): Path<Uuid>,
    Json(request): Json<ApprovalRequest>,
) -> Result<Json<Value>, ExtensionError> {
    let (installation, credentials) = extensions
        .approve(caller.user(), id, &request.permissions)
        .await?;
    Ok(Json(json!({
        "installation": InstallationView::from(&installation),
        "credentials": credentials,
    })))
}

async fn turn_off(
    State(extensions): State<Extensions>,
    Path(id): Path<Uuid>,
) -> Result<Json<InstallationView>, ExtensionError> {
    Ok(Json(InstallationView::from(
        &extensions.switch(id, false).await?,
    )))
}

async fn turn_on(
    State(extensions): State<Extensions>,
    Path(id): Path<Uuid>,
) -> Result<Json<InstallationView>, ExtensionError> {
    Ok(Json(InstallationView::from(
        &extensions.switch(id, true).await?,
    )))
}

async fn remove(
    State(extensions): State<Extensions>,
    Path(id): Path<Uuid>,
) -> Result<StatusCode, ExtensionError> {
    extensions.remove(id).await?;
    Ok(StatusCode::NO_CONTENT)
}

async fn calls(
    State(extensions): State<Extensions>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, ExtensionError> {
    Ok(Json(json!({ "calls": extensions.recent_calls(id).await? })))
}

async fn pages(
    State(extensions): State<Extensions>,
    caller: Caller,
) -> Result<Json<Value>, ExtensionError> {
    Ok(Json(
        json!({ "pages": extensions.pages_for(&caller).await? }),
    ))
}
