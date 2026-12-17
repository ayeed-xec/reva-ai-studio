use std::sync::{Arc, Once};

use sqlx::PgPool;
use studio_auth::config::{IdentityConfig, LocalAccountConfig};
use studio_auth::error::AuthError;
use studio_auth::groups::{self, Admission, GroupMap};
use studio_auth::http::{AuthState, SignInMethod};
use studio_auth::local::NewLocalAccount;
use studio_auth::oidc::{OidcClient, OidcError};
use studio_auth::persona::Persona;
use studio_auth::roles::{self, RoleError};
use studio_auth::secret::{SecretFileError, SecretString};
use studio_auth::service::{self, OidcSignIn};
use studio_plugin::Catalogue;
use time::OffsetDateTime;
use url::Url;

use crate::config::EmergencyAdminConfig;
use crate::registry;
use crate::settings::sign_in::ActiveSignIn;

const EMERGENCY_ADMIN_NAME: &str = "Emergency administrator";

pub struct SignInSources {
    pub file: Option<IdentityConfig>,
    pub emergency_admin: Option<EmergencyAdminConfig>,
    pub saved: Option<ActiveSignIn>,
}

#[derive(Debug, thiserror::Error)]
pub enum IdentityError {
    #[error("the identity provider named in identity.issuer could not be set up: {0}")]
    Oidc(#[from] OidcError),
    #[error("identity.accounts: {0}")]
    PasswordFile(#[from] SecretFileError),
    #[error("the local account {username} from identity.accounts could not be created: {source}")]
    Account { username: String, source: AuthError },
    #[error(
        "identity.groups maps the directory group {group:?} to the role {role:?}, which does not exist; create that role first or map the group to an existing role key such as admin, faculty, researcher or student"
    )]
    UnknownRole { group: String, role: String },
    #[error(
        "emergency_admin.username {0} is the username of an existing account that was not created as the emergency administrator; choose a username no one uses"
    )]
    EmergencyUsernameTaken(String),
    #[error("the roles could not be checked at start-up: {0}")]
    Roles(#[from] RoleError),
}

pub async fn start(
    sources: SignInSources,
    public_url: &Url,
    pool: PgPool,
    catalogue: &Catalogue,
) -> Result<AuthState, IdentityError> {
    let now = OffsetDateTime::now_utc();
    if let Some(admin) = &sources.emergency_admin {
        ensure_emergency_account(&pool, admin, now).await?;
        let password = SecretString::from_file(&admin.password_file)?;
        service::set_local_password(&pool, &admin.username, password)
            .await
            .map_err(|source| IdentityError::Account {
                username: admin.username.clone(),
                source,
            })?;
    }
    let auth = match (sources.saved, sources.file) {
        (Some(saved), file) => {
            settle_permissions(&pool, catalogue, now).await?;
            release_directory_roles(&pool, now).await?;
            if let Some(IdentityConfig::Local(local)) = file {
                for account in local.accounts {
                    ensure_account(&pool, account, now).await?;
                }
            }
            AuthState::new(pool, saved_method(saved, public_url).await)
        }
        (None, Some(file)) => sign_in(file, public_url, pool, catalogue).await?,
        (None, None) => {
            settle_permissions(&pool, catalogue, now).await?;
            AuthState::new(pool, SignInMethod::Local)
        }
    };
    Ok(match &sources.emergency_admin {
        Some(admin) => auth
            .with_emergency_admin(&admin.username)
            .also_admitting(&admin.also_admit),
        None => auth,
    })
}

async fn saved_method(saved: ActiveSignIn, public_url: &Url) -> SignInMethod {
    let config = match saved.into_oidc() {
        Ok(Some(config)) => config,
        Ok(None) => return SignInMethod::Local,
        Err(error) => return fall_back(&error),
    };
    match OidcClient::discover(&config, public_url, reqwest::Client::new()).await {
        Ok(client) => SignInMethod::Oidc(Arc::new(OidcSignIn {
            client,
            admission: Admission::new(None, config.access_contact),
        })),
        Err(error) => fall_back(&error),
    }
}

fn fall_back(error: &dyn std::error::Error) -> SignInMethod {
    tracing::error!(
        %error,
        "single sign-on turned on in the studio could not start; only the emergency administrator can sign in until it is fixed in Administration, Sign-in"
    );
    SignInMethod::EmergencyOnly
}

pub async fn sign_in(
    config: IdentityConfig,
    public_url: &Url,
    pool: PgPool,
    catalogue: &Catalogue,
) -> Result<AuthState, IdentityError> {
    let now = OffsetDateTime::now_utc();
    settle_permissions(&pool, catalogue, now).await?;
    let method = match config {
        IdentityConfig::Oidc(oidc) => {
            match &oidc.groups {
                Some(groups) => check_groups(&pool, groups).await?,
                None => release_directory_roles(&pool, now).await?,
            }
            let client = OidcClient::discover(&oidc, public_url, reqwest::Client::new()).await?;
            SignInMethod::Oidc(Arc::new(OidcSignIn {
                client,
                admission: Admission::new(oidc.groups, oidc.access_contact),
            }))
        }
        IdentityConfig::Local(local) => {
            for account in local.accounts {
                ensure_account(&pool, account, now).await?;
            }
            SignInMethod::Local
        }
    };
    Ok(AuthState::new(pool, method))
}

async fn settle_permissions(
    pool: &PgPool,
    catalogue: &Catalogue,
    now: OffsetDateTime,
) -> Result<(), IdentityError> {
    let given = roles::give_unheld_permissions_to_admin(pool, catalogue, now).await?;
    if !given.is_empty() {
        tracing::info!(permissions = ?given, "gave the Admin role the permissions no role held");
    }
    let grants = undeclared_grants(pool, catalogue).await?;
    if !grants.turned_off.is_empty() {
        static REPORTED: Once = Once::new();
        REPORTED.call_once(|| {
            tracing::info!(
                permissions = ?grants.turned_off,
                "roles grant permissions of plugins this studio has not enabled; they grant nothing until studio.toml enables those plugins"
            );
        });
    }
    if !grants.unknown.is_empty() {
        tracing::warn!(
            permissions = ?grants.unknown,
            "roles grant permissions that no enabled plugin declares; they grant nothing until a plugin declares them"
        );
    }
    Ok(())
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct UndeclaredGrants {
    pub turned_off: Vec<String>,
    pub unknown: Vec<String>,
}

pub async fn undeclared_grants(
    pool: &PgPool,
    catalogue: &Catalogue,
) -> Result<UndeclaredGrants, RoleError> {
    let (turned_off, unknown) = roles::unknown_permissions(pool, catalogue)
        .await?
        .into_iter()
        .partition(|name| registry::built_in_plugin_declaring(name).is_some());
    Ok(UndeclaredGrants {
        turned_off,
        unknown,
    })
}

async fn check_groups(pool: &PgPool, groups: &GroupMap) -> Result<(), IdentityError> {
    let unknown = roles::unknown_role_keys(pool, groups.mappings().map(|(_, role)| role)).await?;
    match groups
        .mappings()
        .find(|(_, role)| unknown.iter().any(|key| key == role.as_str()))
    {
        Some((group, role)) => Err(IdentityError::UnknownRole {
            group: group.to_owned(),
            role: role.to_string(),
        }),
        None => Ok(()),
    }
}

async fn release_directory_roles(pool: &PgPool, now: OffsetDateTime) -> Result<(), IdentityError> {
    if groups::stored_groups(pool)
        .await
        .map_err(RoleError::from)?
        .is_some()
    {
        return Ok(());
    }
    let released = roles::release_directory_roles(pool, now).await?;
    if released > 0 {
        tracing::info!(
            released,
            "no directory group is mapped to a role, so roles once given by directory groups are now managed in the studio"
        );
    }
    Ok(())
}

async fn ensure_emergency_account(
    pool: &PgPool,
    admin: &EmergencyAdminConfig,
    now: OffsetDateTime,
) -> Result<(), IdentityError> {
    let username = admin.username.clone();
    let failed = |source| IdentityError::Account {
        username: username.clone(),
        source,
    };
    let created = service::create_emergency_account(
        pool,
        NewLocalAccount {
            username: admin.username.clone(),
            password: SecretString::from_file(&admin.password_file)?,
            display_name: EMERGENCY_ADMIN_NAME.to_owned(),
            persona: Persona::Admin,
        },
        now,
    )
    .await;
    match created {
        Ok(_) => {
            tracing::info!(%username, "created the emergency administrator");
            Ok(())
        }
        Err(AuthError::UsernameTaken(_)) => {
            if !service::is_emergency_account(pool, &username)
                .await
                .map_err(failed)?
            {
                return Err(IdentityError::EmergencyUsernameTaken(username));
            }
            if let Some(user) = service::local_account(pool, &username)
                .await
                .map_err(failed)?
                && roles::ensure_role(pool, user, Persona::Admin, now).await?
            {
                tracing::info!(%username, "gave the emergency administrator the Admin role again");
            }
            Ok(())
        }
        Err(source) => Err(failed(source)),
    }
}

async fn ensure_account(
    pool: &PgPool,
    account: LocalAccountConfig,
    now: OffsetDateTime,
) -> Result<(), IdentityError> {
    let password = SecretString::from_file(&account.password_file)?;
    let username = account.username.clone();
    let persona = account.persona;
    let created = service::create_local_account(
        pool,
        NewLocalAccount {
            username: account.username,
            password,
            display_name: account.display_name,
            persona,
        },
        now,
    )
    .await;
    match created {
        Ok(_) => {
            tracing::info!(%username, "created the local account named in identity.accounts");
            Ok(())
        }
        Err(AuthError::UsernameTaken(_)) => {
            let user = service::local_account(pool, &username)
                .await
                .map_err(|source| IdentityError::Account {
                    username: username.clone(),
                    source,
                })?;
            if let Some(user) = user
                && roles::ensure_role(pool, user, persona, now).await?
            {
                tracing::info!(%username, role = persona.label(), "gave the local account named in identity.accounts its role again");
            }
            Ok(())
        }
        Err(source) => Err(IdentityError::Account { username, source }),
    }
}
