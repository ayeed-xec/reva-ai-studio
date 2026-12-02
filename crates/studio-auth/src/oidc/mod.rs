pub mod id_token;

use std::time::Duration;

use jsonwebtoken::jwk::JwkSet;
use reqwest::StatusCode;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use time::OffsetDateTime;
use tokio::sync::RwLock;
use url::Url;

use crate::config::{IssuerUrl, OidcConfig};
use crate::pkce::PkceVerifier;
use crate::secret::{SecretFileError, SecretString};
use id_token::{IdTokenError, IdTokenVerifier, VerifiedIdentity};

pub const CALLBACK_PATH: &str = "/api/auth/oidc/callback";

const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const SCOPES: &str = "openid profile email";

pub struct OidcClient {
    http: reqwest::Client,
    issuer: IssuerUrl,
    client_id: String,
    client_secret: SecretString,
    redirect_url: Url,
    authorization_endpoint: Url,
    token_endpoint: Url,
    jwks_uri: Url,
    verifier: RwLock<IdTokenVerifier>,
}

pub struct AuthorizationRequest<'a> {
    pub state: &'a str,
    pub nonce: &'a str,
    pub verifier: &'a PkceVerifier,
}

#[derive(Deserialize)]
struct ProviderMetadata {
    issuer: String,
    authorization_endpoint: Url,
    token_endpoint: Url,
    jwks_uri: Url,
}

#[derive(Deserialize)]
struct TokenResponse {
    id_token: String,
}

#[derive(Deserialize)]
struct TokenErrorResponse {
    error: String,
}

impl OidcClient {
    pub async fn discover(
        config: &OidcConfig,
        public_url: &Url,
        http: reqwest::Client,
    ) -> Result<Self, OidcError> {
        let client_secret = SecretString::from_file(&config.client_secret_file)?;
        let redirect_url = public_url
            .join(CALLBACK_PATH)
            .map_err(OidcError::InvalidUrl)?;
        let discovery_url = config
            .issuer
            .discovery_url()
            .map_err(OidcError::InvalidUrl)?;
        let metadata: ProviderMetadata = fetch_json(&http, &discovery_url).await?;
        if metadata.issuer != config.issuer.as_str() {
            return Err(OidcError::IssuerMismatch {
                configured: config.issuer.as_str().to_owned(),
                published: metadata.issuer,
            });
        }
        let keys: JwkSet = fetch_json(&http, &metadata.jwks_uri).await?;
        let verifier = IdTokenVerifier::new(config.issuer.clone(), config.client_id.clone(), keys);
        Ok(Self {
            http,
            issuer: config.issuer.clone(),
            client_id: config.client_id.clone(),
            client_secret,
            redirect_url,
            authorization_endpoint: metadata.authorization_endpoint,
            token_endpoint: metadata.token_endpoint,
            jwks_uri: metadata.jwks_uri,
            verifier: RwLock::new(verifier),
        })
    }

    pub fn issuer(&self) -> &IssuerUrl {
        &self.issuer
    }

    pub fn authorization_url(&self, request: &AuthorizationRequest<'_>) -> Url {
        let mut url = self.authorization_endpoint.clone();
        url.query_pairs_mut()
            .append_pair("client_id", &self.client_id)
            .append_pair("response_type", "code")
            .append_pair("response_mode", "query")
            .append_pair("redirect_uri", self.redirect_url.as_str())
            .append_pair("scope", SCOPES)
            .append_pair("state", request.state)
            .append_pair("nonce", request.nonce)
            .append_pair("code_challenge", &request.verifier.challenge())
            .append_pair("code_challenge_method", "S256");
        url
    }

    pub async fn exchange_code(
        &self,
        code: &str,
        verifier: &PkceVerifier,
    ) -> Result<String, OidcError> {
        let unreachable = |source| OidcError::Unreachable {
            url: self.token_endpoint.clone(),
            source,
        };
        let response = self
            .http
            .post(self.token_endpoint.clone())
            .timeout(REQUEST_TIMEOUT)
            .form(&[
                ("grant_type", "authorization_code"),
                ("code", code),
                ("redirect_uri", self.redirect_url.as_str()),
                ("client_id", &self.client_id),
                ("client_secret", self.client_secret.expose()),
                ("code_verifier", verifier.as_str()),
            ])
            .send()
            .await
            .map_err(unreachable)?;
        let status = response.status();
        if !status.is_success() {
            let error = response
                .json::<TokenErrorResponse>()
                .await
                .map_or_else(|_| "no error code".to_owned(), |body| body.error);
            return Err(OidcError::CodeRefused { status, error });
        }
        let tokens: TokenResponse = response.json().await.map_err(unreachable)?;
        Ok(tokens.id_token)
    }

    pub async fn verify(
        &self,
        id_token: &str,
        nonce: &str,
        now: OffsetDateTime,
    ) -> Result<VerifiedIdentity, OidcError> {
        let first_attempt = self.verifier.read().await.verify(id_token, nonce, now);
        match first_attempt {
            Err(IdTokenError::UnknownKey(_)) => {
                let keys: JwkSet = fetch_json(&self.http, &self.jwks_uri).await?;
                let mut verifier = self.verifier.write().await;
                verifier.replace_keys(keys);
                Ok(verifier.verify(id_token, nonce, now)?)
            }
            other => Ok(other?),
        }
    }
}

async fn fetch_json<T: DeserializeOwned>(
    http: &reqwest::Client,
    url: &Url,
) -> Result<T, OidcError> {
    let unreachable = |source| OidcError::Unreachable {
        url: url.clone(),
        source,
    };
    http.get(url.clone())
        .timeout(REQUEST_TIMEOUT)
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(unreachable)?
        .json()
        .await
        .map_err(unreachable)
}

#[derive(Debug, thiserror::Error)]
pub enum OidcError {
    #[error("the OIDC client secret is not available: {0}")]
    Secret(#[from] SecretFileError),
    #[error("an identity provider URL is not valid: {0}")]
    InvalidUrl(url::ParseError),
    #[error("the identity provider at {url} did not answer as expected: {source}")]
    Unreachable { url: Url, source: reqwest::Error },
    #[error(
        "the identity provider publishes issuer `{published}` but [identity] issuer is `{configured}`; correct the configuration"
    )]
    IssuerMismatch {
        configured: String,
        published: String,
    },
    #[error("the identity provider refused the sign-in code with {status} ({error})")]
    CodeRefused { status: StatusCode, error: String },
    #[error(transparent)]
    IdToken(#[from] IdTokenError),
}
