use std::sync::Arc;

use sqlx::PgPool;
use studio_auth::config::{IdentityConfig, LocalAccountConfig};
use studio_auth::error::AuthError;
use studio_auth::groups::{Admission, GroupMap};
use studio_auth::http::{AuthState, SignInMethod};
use studio_auth::local::NewLocalAccount;
use studio_auth::oidc::{OidcClient, OidcError};
use studio_auth::roles::{self, RoleError};
use studio_auth::secret::{SecretFileError, SecretString};
use studio_auth::service::{self, OidcSignIn};
use studio_plugin::Catalogue;
use time::OffsetDateTime;
use url::Url;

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
    #[error("the roles could not be checked at start-up: {0}")]
    Roles(#[from] RoleError),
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
    let unknown = roles::unknown_permissions(pool, catalogue).await?;
    if !unknown.is_empty() {
        tracing::warn!(
            permissions = ?unknown,
            "roles grant permissions that no enabled plugin declares; they grant nothing until a plugin declares them"
        );
    }
    Ok(())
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
    let released = roles::release_directory_roles(pool, now).await?;
    if released > 0 {
        tracing::info!(
            released,
            "identity.groups is not set, so roles once given by directory groups are now managed in the studio"
        );
    }
    Ok(())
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
