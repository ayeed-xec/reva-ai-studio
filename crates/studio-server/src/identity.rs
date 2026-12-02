use std::sync::Arc;

use sqlx::PgPool;
use studio_auth::config::{IdentityConfig, LocalAccountConfig};
use studio_auth::error::AuthError;
use studio_auth::groups::Admission;
use studio_auth::http::{AuthState, SignInMethod};
use studio_auth::local::NewLocalAccount;
use studio_auth::oidc::{OidcClient, OidcError};
use studio_auth::secret::{SecretFileError, SecretString};
use studio_auth::service::{self, OidcSignIn};
use url::Url;

#[derive(Debug, thiserror::Error)]
pub enum IdentityError {
    #[error("the identity provider named in identity.issuer could not be set up: {0}")]
    Oidc(#[from] OidcError),
    #[error("identity.accounts: {0}")]
    PasswordFile(#[from] SecretFileError),
    #[error("the local account {username} from identity.accounts could not be created: {source}")]
    Account { username: String, source: AuthError },
}

pub async fn sign_in(
    config: IdentityConfig,
    public_url: &Url,
    pool: PgPool,
) -> Result<AuthState, IdentityError> {
    let method = match config {
        IdentityConfig::Oidc(oidc) => {
            let client = OidcClient::discover(&oidc, public_url, reqwest::Client::new()).await?;
            SignInMethod::Oidc(Arc::new(OidcSignIn {
                client,
                admission: Admission::new(oidc.groups, oidc.access_contact),
            }))
        }
        IdentityConfig::Local(local) => {
            for account in local.accounts {
                ensure_account(&pool, account).await?;
            }
            SignInMethod::Local
        }
    };
    Ok(AuthState::new(pool, method))
}

async fn ensure_account(pool: &PgPool, account: LocalAccountConfig) -> Result<(), IdentityError> {
    let password = SecretString::from_file(&account.password_file)?;
    let username = account.username.clone();
    let created = service::create_local_account(
        pool,
        NewLocalAccount {
            username: account.username,
            password,
            display_name: account.display_name,
            persona: account.persona,
        },
    )
    .await;
    match created {
        Ok(_) => {
            tracing::info!(%username, "created the local account named in identity.accounts");
            Ok(())
        }
        Err(AuthError::UsernameTaken(_)) => Ok(()),
        Err(source) => Err(IdentityError::Account { username, source }),
    }
}
