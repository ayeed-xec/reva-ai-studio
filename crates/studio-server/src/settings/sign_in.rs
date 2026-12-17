use std::sync::Arc;

use axum::Json;
use axum::extract::{Path, State};
use serde::{Deserialize, Serialize};
use studio_auth::config::{IssuerUrl, OidcConfig};
use studio_auth::groups::{self, AcceptedDomains, Admission, SignInRules};
use studio_auth::http::SignInMethod;
use studio_auth::oidc::{CALLBACK_PATH, OidcClient};
use studio_auth::roles::{self, RoleKey, RoleScope};
use studio_auth::secret::{Credential, SecretSource, SecretStamp, SecretString};
use studio_auth::service::OidcSignIn;
use studio_auth::trial::{TRIAL_PATH, TrialOutcome};
use studio_auth::user::UserId;
use studio_plugin::Caller;
use time::OffsetDateTime;

use super::store::{self, Saved};
use super::{Settings, SettingsError};

const DRAFT: &str = "sign_in.draft";
const ACTIVE: &str = "sign_in";
const DRAFT_SECRET: &str = "sign_in.draft.client_secret";
const ACTIVE_SECRET: &str = "sign_in.client_secret";
const LONGEST_FIELD: usize = 200;
const NOT_A_GLOBAL_ROLE: &str =
    "Choose one of the roles in the list. Reload the page if a role was just added or removed.";

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SignInMode {
    Local,
    Entra,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignInSettings {
    pub mode: SignInMode,
    pub issuer: Option<String>,
    pub client_id: Option<String>,
    pub access_contact: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct SignInForm {
    mode: SignInMode,
    #[serde(default)]
    issuer: String,
    #[serde(default)]
    tenant_id: String,
    #[serde(default)]
    client_id: String,
    #[serde(default)]
    client_secret: Option<SecretString>,
    #[serde(default)]
    access_contact: String,
}

pub struct ActiveSignIn {
    pub settings: SignInSettings,
    pub client_secret: Option<SecretString>,
}

#[derive(Serialize)]
pub(crate) struct SignInView {
    redirect_uri: String,
    emergency_admin: Option<String>,
    now: NowView,
    file: Option<SignInSettings>,
    draft: Option<DraftView>,
    rules: RulesView,
}

#[derive(Serialize)]
struct RulesView {
    accepted_domains: Vec<String>,
    default_role: String,
    roles: Vec<RoleChoice>,
    groups: Vec<GroupRole>,
    file_groups: Vec<GroupRole>,
}

#[derive(Serialize)]
struct RoleChoice {
    key: String,
    name: String,
}

#[derive(Serialize)]
struct GroupRole {
    group: String,
    role: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RulesForm {
    accepted_domains: Vec<String>,
    default_role: String,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct GroupForm {
    role: String,
}

#[derive(Serialize)]
struct NowView {
    method: &'static str,
    source: Source,
    turned_on: Option<Saved>,
    failed_to_start: bool,
}

#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "snake_case")]
enum Source {
    File,
    Studio,
    Default,
}

#[derive(Serialize)]
struct DraftView {
    #[serde(flatten)]
    settings: SignInSettings,
    saved: Saved,
    client_secret: Option<SecretStamp>,
    test: Option<TrialOutcome>,
    test_waiting: bool,
    differs: bool,
}

#[derive(Serialize)]
pub(crate) struct TestStarted {
    open: &'static str,
}

pub async fn active(
    pool: &sqlx::PgPool,
    secrets: &dyn SecretSource,
) -> Result<Option<ActiveSignIn>, SettingsError> {
    let Some((value, _)) = store::saved(pool, ACTIVE).await? else {
        return Ok(None);
    };
    Ok(Some(ActiveSignIn {
        settings: serde_json::from_value(value)?,
        client_secret: secrets.read(ACTIVE_SECRET).await?,
    }))
}

impl ActiveSignIn {
    pub fn into_oidc(self) -> Result<Option<OidcConfig>, SettingsError> {
        match (self.settings.mode, self.client_secret) {
            (SignInMode::Local, _) => Ok(None),
            (SignInMode::Entra, secret) => oidc_config(&self.settings, secret).map(Some),
        }
    }
}

fn oidc_config(
    settings: &SignInSettings,
    secret: Option<SecretString>,
) -> Result<OidcConfig, SettingsError> {
    let missing = |what: &str| {
        SettingsError::Invalid(format!(
            "The saved sign-in settings have no {what}. Enter it and save again."
        ))
    };
    let issuer = settings.issuer.clone().ok_or_else(|| missing("issuer"))?;
    Ok(OidcConfig {
        issuer: IssuerUrl::try_from(issuer)
            .map_err(|error| SettingsError::Invalid(error.to_string()))?,
        client_id: settings
            .client_id
            .clone()
            .ok_or_else(|| missing("client ID"))?,
        client_secret_file: Credential::Stored(secret.ok_or_else(|| missing("client secret"))?),
        access_contact: settings.access_contact.clone().unwrap_or_default(),
        groups: None,
    })
}

fn field(text: &str, empty: &str) -> Result<String, SettingsError> {
    let text = text.trim();
    if text.is_empty() {
        return Err(SettingsError::Invalid(empty.to_owned()));
    }
    if text.chars().count() > LONGEST_FIELD {
        return Err(SettingsError::Invalid(format!(
            "One of the values is longer than {LONGEST_FIELD} characters. Check what was pasted and save again."
        )));
    }
    Ok(text.to_owned())
}

impl TryFrom<&SignInForm> for SignInSettings {
    type Error = SettingsError;

    fn try_from(form: &SignInForm) -> Result<Self, SettingsError> {
        if form.mode == SignInMode::Local {
            return Ok(Self {
                mode: SignInMode::Local,
                issuer: None,
                client_id: None,
                access_contact: None,
            });
        }
        let invalid = |error: studio_auth::config::IssuerUrlError| {
            SettingsError::Invalid(format!("{error}."))
        };
        let issuer = if form.tenant_id.trim().is_empty() {
            let issuer = field(
                &form.issuer,
                "Enter the tenant ID from the app registration, or the issuer address.",
            )?;
            IssuerUrl::try_from(issuer).map_err(invalid)?
        } else {
            IssuerUrl::of_entra_tenant(&form.tenant_id).map_err(invalid)?
        };
        Ok(Self {
            mode: SignInMode::Entra,
            issuer: Some(issuer.as_str().to_owned()),
            client_id: Some(field(
                &form.client_id,
                "Enter the application (client) ID from the app registration.",
            )?),
            access_contact: Some(field(
                &form.access_contact,
                "Say whom people should contact to be given access, such as an email address.",
            )?),
        })
    }
}

fn actor(caller: &Caller) -> UserId {
    UserId::from_uuid(caller.user().as_uuid())
}

fn revision(saved: &Saved) -> String {
    saved.saved_at.unix_timestamp_nanos().to_string()
}

async fn draft(settings: &Settings) -> Result<Option<(SignInSettings, Saved)>, SettingsError> {
    store::saved(&settings.pool, DRAFT)
        .await?
        .map(|(value, saved)| Ok((serde_json::from_value(value)?, saved)))
        .transpose()
}

async fn global_roles(settings: &Settings) -> Result<Vec<RoleChoice>, SettingsError> {
    Ok(roles::roles(&settings.pool)
        .await?
        .into_iter()
        .filter(|role| role.scope == RoleScope::Global)
        .map(|role| RoleChoice {
            key: role.key.into(),
            name: role.name,
        })
        .collect())
}

async fn global_role(settings: &Settings, key: &str) -> Result<RoleKey, SettingsError> {
    let invalid = || SettingsError::Invalid(NOT_A_GLOBAL_ROLE.to_owned());
    global_roles(settings)
        .await?
        .into_iter()
        .find(|role| role.key == key)
        .ok_or_else(invalid)
        .and_then(|role| RoleKey::try_from(role.key).map_err(|_| invalid()))
}

fn pairs(groups: Option<&groups::GroupMap>) -> Vec<GroupRole> {
    groups
        .into_iter()
        .flat_map(groups::GroupMap::mappings)
        .map(|(group, role)| GroupRole {
            group: group.to_owned(),
            role: role.to_string(),
        })
        .collect()
}

fn file_groups(running: &SignInMethod) -> Vec<GroupRole> {
    match running {
        SignInMethod::Oidc(sign_in) => pairs(sign_in.admission.file_groups()),
        SignInMethod::Local | SignInMethod::EmergencyOnly => Vec::new(),
    }
}

async fn rules_view(
    settings: &Settings,
    running: &SignInMethod,
) -> Result<RulesView, SettingsError> {
    let rules = groups::rules(&settings.pool).await?;
    let stored = groups::stored_groups(&settings.pool).await?;
    Ok(RulesView {
        accepted_domains: rules.accepted_domains.into(),
        default_role: rules.default_role,
        roles: global_roles(settings).await?,
        file_groups: file_groups(running),
        groups: pairs(stored.as_ref()),
    })
}

pub(crate) async fn save_rules(
    State(settings): State<Settings>,
    caller: Caller,
    Json(form): Json<RulesForm>,
) -> Result<Json<SignInView>, SettingsError> {
    let rules = SignInRules {
        accepted_domains: AcceptedDomains::try_from(form.accepted_domains)
            .map_err(|error| SettingsError::Invalid(error.to_string()))?,
        default_role: global_role(&settings, &form.default_role).await?.into(),
    };
    groups::save_rules(&settings.pool, &rules, actor(&caller), settings.clock.now()).await?;
    tracing::info!(
        domains = ?rules.accepted_domains.as_slice(),
        default_role = %rules.default_role,
        "an administrator changed who may sign in"
    );
    view(State(settings)).await
}

pub(crate) async fn map_group(
    State(settings): State<Settings>,
    caller: Caller,
    Path(group): Path<String>,
    Json(form): Json<GroupForm>,
) -> Result<Json<SignInView>, SettingsError> {
    let allowed = |character: char| character.is_ascii_alphanumeric() || "-_.".contains(character);
    if group.is_empty() || group.len() > LONGEST_FIELD || !group.chars().all(allowed) {
        return Err(SettingsError::Invalid(
            "Enter the group's Object ID from Microsoft Entra, such as 1b2c3d4e-0000-4a5b-8c6d-7e8f9a0b1c2d.".to_owned(),
        ));
    }
    let role = global_role(&settings, &form.role).await?;
    groups::map_group(
        &settings.pool,
        &group,
        &role,
        actor(&caller),
        settings.clock.now(),
    )
    .await?;
    tracing::info!(%group, %role, "an administrator mapped a directory group to a role");
    view(State(settings)).await
}

pub(crate) async fn unmap_group(
    State(settings): State<Settings>,
    Path(group): Path<String>,
) -> Result<Json<SignInView>, SettingsError> {
    if !groups::unmap_group(&settings.pool, &group).await? {
        return Err(SettingsError::Invalid(
            "This group is not mapped to a role any more. Reload the page.".to_owned(),
        ));
    }
    tracing::info!(%group, "an administrator removed a directory group's role");
    if groups::stored_groups(&settings.pool).await?.is_none()
        && file_groups(&settings.auth.method()).is_empty()
    {
        roles::release_directory_roles(&settings.pool, settings.clock.now()).await?;
    }
    view(State(settings)).await
}

pub(crate) async fn view(
    State(settings): State<Settings>,
) -> Result<Json<SignInView>, SettingsError> {
    let running = settings.auth.method();
    let rules = rules_view(&settings, &running).await?;
    let active = store::saved(&settings.pool, ACTIVE).await?;
    let active_settings = active
        .as_ref()
        .map(|(value, _)| serde_json::from_value::<SignInSettings>(value.clone()))
        .transpose()?;
    let active_mode = active_settings.as_ref().map(|active| active.mode);
    let in_force = active_settings.or_else(|| settings.from_file.sign_in.clone());
    let draft = match draft(&settings).await? {
        Some((draft, saved)) => {
            let trial = settings
                .auth
                .trial_status()
                .filter(|trial| trial.revision == revision(&saved));
            Some(DraftView {
                client_secret: settings.secrets.stamp(DRAFT_SECRET).await?,
                test_waiting: trial.as_ref().is_some_and(|trial| trial.outcome.is_none()),
                test: trial.and_then(|trial| trial.outcome),
                differs: in_force
                    .as_ref()
                    .map_or(draft.mode != SignInMode::Local, |now| *now != draft),
                settings: draft,
                saved,
            })
        }
        None => None,
    };
    let source = match (&active, &settings.from_file.sign_in) {
        (Some(_), _) => Source::Studio,
        (None, Some(_)) => Source::File,
        (None, None) => Source::Default,
    };
    Ok(Json(SignInView {
        redirect_uri: settings
            .public_url
            .join(CALLBACK_PATH)
            .map_or_else(|_| CALLBACK_PATH.to_owned(), String::from),
        emergency_admin: settings.emergency_admin.clone(),
        now: NowView {
            method: match running {
                SignInMethod::Oidc(_) => "oidc",
                SignInMethod::Local => "local",
                SignInMethod::EmergencyOnly => "emergency_only",
            },
            source,
            failed_to_start: active_mode == Some(SignInMode::Entra)
                && !matches!(running, SignInMethod::Oidc(_)),
            turned_on: active.map(|(_, saved)| saved),
        },
        file: settings.from_file.sign_in.clone(),
        draft,
        rules,
    }))
}

pub(crate) async fn save(
    State(settings): State<Settings>,
    caller: Caller,
    Json(form): Json<SignInForm>,
) -> Result<Json<SignInView>, SettingsError> {
    let saving = SignInSettings::try_from(&form)?;
    let secret = form
        .client_secret
        .filter(|secret| !secret.expose().trim().is_empty());
    let now = settings.clock.now();
    if saving.mode == SignInMode::Entra {
        match &secret {
            Some(secret) => {
                settings
                    .secrets
                    .write(DRAFT_SECRET, secret, actor(&caller), now)
                    .await?;
            }
            None if settings.secrets.stamp(DRAFT_SECRET).await?.is_none() => {
                return Err(SettingsError::Invalid(
                    "Paste the client secret from the app registration.".to_owned(),
                ));
            }
            None => {}
        }
    }
    store::save(
        &settings.pool,
        DRAFT,
        &serde_json::to_value(&saving)?,
        caller.user().as_uuid(),
        now,
    )
    .await?;
    view(State(settings)).await
}

pub(crate) async fn test(
    State(settings): State<Settings>,
    caller: Caller,
) -> Result<Json<TestStarted>, SettingsError> {
    let (draft, saved) = draft(&settings)
        .await?
        .filter(|(draft, _)| draft.mode == SignInMode::Entra)
        .ok_or(SettingsError::NoDraft)?;
    let config = oidc_config(&draft, settings.secrets.read(DRAFT_SECRET).await?)?;
    let client = OidcClient::discover(&config, &settings.public_url, settings.http.clone())
        .await
        .map_err(SettingsError::Discovery)?;
    settings.auth.prepare_trial(
        Arc::new(OidcSignIn {
            client,
            admission: Admission::new(None, config.access_contact),
        }),
        revision(&saved),
        actor(&caller),
    );
    Ok(Json(TestStarted { open: TRIAL_PATH }))
}

pub(crate) async fn turn_on(
    State(settings): State<Settings>,
    caller: Caller,
) -> Result<Json<SignInView>, SettingsError> {
    let (draft, saved) = draft(&settings).await?.ok_or(SettingsError::NoDraft)?;
    if draft.mode == SignInMode::Entra && settings.emergency_admin.is_none() {
        return Err(SettingsError::Invalid(
            "Set up an emergency administrator in the server configuration first, so that someone can still sign in if single sign-on breaks.".to_owned(),
        ));
    }
    let method = match draft.mode {
        SignInMode::Local => SignInMethod::Local,
        SignInMode::Entra => SignInMethod::Oidc(
            settings
                .auth
                .passed_trial(&revision(&saved))
                .ok_or(SettingsError::NotTested)?,
        ),
    };
    let now: OffsetDateTime = settings.clock.now();
    if draft.mode == SignInMode::Entra {
        let secret = settings
            .secrets
            .read(DRAFT_SECRET)
            .await?
            .ok_or(SettingsError::NoDraft)?;
        settings
            .secrets
            .write(ACTIVE_SECRET, &secret, actor(&caller), now)
            .await?;
    }
    store::save(
        &settings.pool,
        ACTIVE,
        &serde_json::to_value(&draft)?,
        caller.user().as_uuid(),
        now,
    )
    .await?;
    if draft.mode == SignInMode::Entra && groups::stored_groups(&settings.pool).await?.is_none() {
        roles::release_directory_roles(&settings.pool, now).await?;
    }
    settings.auth.switch_to(method);
    tracing::info!(mode = ?draft.mode, "an administrator turned on new sign-in settings");
    view(State(settings)).await
}
