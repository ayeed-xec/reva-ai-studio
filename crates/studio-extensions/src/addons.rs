use axum::Json;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use serde::Deserialize;
use serde_json::{Value, json};
use studio_plugin::{
    Caller, Permission, Persona, Plugin, PluginState, Policy, PolicyField, PolicyOption, Problem,
    Routes, WorkCheck,
};

use crate::domain::{Installation, InstallationView};
use crate::error::ExtensionError;
use crate::service::ManifestSource;
use crate::{Extensions, permissions};

pub const ID: &str = "extensions";

const ADMINS_ONLY: &str = "admins_only";
const WITH_APPROVAL: &str = "faculty_with_approval";
const WITHOUT_APPROVAL: &str = "faculty_without_approval";

pub const FACULTY_INSTALL: PolicyField = PolicyField::choice(
    "extensions.faculty_install",
    "Who adds add-ons",
    "Faculty who add an add-on can use it with their classes. An add-on only ever sees what the person using it may see.",
    &[
        PolicyOption {
            value: ADMINS_ONLY,
            label: "Only administrators",
        },
        PolicyOption {
            value: WITH_APPROVAL,
            label: "Faculty too, after an administrator approves it",
        },
        PolicyOption {
            value: WITHOUT_APPROVAL,
            label: "Faculty too, without waiting for approval",
        },
    ],
    ADMINS_ONLY,
);

#[derive(Clone)]
pub struct AddOns(Extensions);

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct FacultyInstall {
    manifest_url: Option<String>,
    manifest: Option<Value>,
}

impl Extensions {
    pub fn addons(&self) -> AddOns {
        AddOns(self.clone())
    }
}

impl Plugin for AddOns {
    fn id(&self) -> &'static str {
        ID
    }

    fn permissions(&self) -> &'static [Permission] {
        &[]
    }

    fn routes(&self) -> Routes {
        Routes::new()
    }

    fn title(&self) -> &'static str {
        "Add-ons"
    }

    fn summary(&self) -> &'static str {
        "Extra tools from outside the studio, such as office hours or lab feedback."
    }

    fn policies(&self) -> &'static [PolicyField] {
        &[FACULTY_INSTALL]
    }

    fn withheld(&self, policy: &Policy, _persona: Persona) -> Vec<Permission> {
        if policy.choice(&FACULTY_INSTALL) == ADMINS_ONLY {
            vec![Permission::ADDONS_INSTALL]
        } else {
            Vec::new()
        }
    }

    fn running_work(&self, _state: PluginState) -> WorkCheck {
        let extensions = self.0.clone();
        Box::pin(async move {
            let on = extensions
                .installations()
                .await
                .map_err(|error| error.to_string())?
                .iter()
                .filter(|installation| installation.is_available())
                .count();
            Ok(match on {
                0 => Vec::new(),
                1 => vec![
                    "1 add-on is in use. Its pages close until add-ons are turned back on."
                        .to_owned(),
                ],
                many => vec![format!(
                    "{many} add-ons are in use. Their pages close until add-ons are turned back on."
                )],
            })
        })
    }
}

pub(crate) async fn faculty_install(
    State(extensions): State<Extensions>,
    caller: Caller,
    Json(request): Json<FacultyInstall>,
) -> Result<Response, ExtensionError> {
    let choice = extensions
        .0
        .features
        .policy()
        .choice(&FACULTY_INSTALL)
        .to_owned();
    if choice == ADMINS_ONLY {
        return Ok(Problem::new(
            StatusCode::FORBIDDEN,
            "addons_admins_only",
            "Only administrators add add-ons in this studio. Ask an administrator to add it for you.",
        )
        .into_response());
    }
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
    if choice != WITHOUT_APPROVAL {
        return Ok(created(&installation, &Value::Null));
    }
    let yours: Vec<String> = installation
        .manifest
        .permissions
        .iter()
        .filter(|name| {
            permissions::permission(name).is_some_and(|permission| caller.holds(permission))
        })
        .cloned()
        .collect();
    let (installation, credentials) = extensions
        .approve(caller.user(), installation.id, &yours)
        .await?;
    Ok(created(&installation, &json!(credentials)))
}

fn created(installation: &Installation, credentials: &Value) -> Response {
    (
        StatusCode::CREATED,
        Json(json!({
            "installation": InstallationView::from(installation),
            "credentials": credentials,
        })),
    )
        .into_response()
}
