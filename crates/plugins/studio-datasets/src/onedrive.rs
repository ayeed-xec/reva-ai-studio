use std::time::Duration;

use reqwest::StatusCode;
use serde::Deserialize;
use studio_auth::secret::SecretString;
use url::Url;

use crate::config::OneDriveEndpoints;

const SCOPE: &str = "Files.Read offline_access";
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
const CALL_TIMEOUT: Duration = Duration::from_secs(30);
const PAGE_SIZE: &str = "200";
const MAX_PAGES: usize = 50;
const ENTRA_HOST: &str = "login.microsoftonline.com";

pub struct EntraApp {
    pub tenant: String,
    pub client_id: String,
    pub client_secret: SecretString,
}

impl EntraApp {
    pub fn from_issuer(issuer: &str, client_id: &str, client_secret: SecretString) -> Option<Self> {
        let url = Url::parse(issuer).ok()?;
        if url.host_str() != Some(ENTRA_HOST) {
            return None;
        }
        let tenant = url.path_segments()?.next()?.to_owned();
        (!tenant.is_empty()).then(|| Self {
            tenant,
            client_id: client_id.to_owned(),
            client_secret,
        })
    }
}

#[derive(Debug, thiserror::Error)]
pub(crate) enum DriveError {
    #[error("Microsoft refused the OneDrive connection; connect OneDrive again")]
    Expired,
    #[error("OneDrive has no file or folder with that id")]
    Missing,
    #[error("OneDrive did not answer as expected ({0})")]
    Upstream(String),
}

impl From<reqwest::Error> for DriveError {
    fn from(error: reqwest::Error) -> Self {
        Self::Upstream(error.without_url().to_string())
    }
}

#[derive(Deserialize)]
pub(crate) struct Tokens {
    pub(crate) access_token: String,
    #[serde(default)]
    pub(crate) refresh_token: Option<String>,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct DriveItem {
    pub(crate) id: String,
    pub(crate) name: String,
    #[serde(default)]
    pub(crate) size: u64,
    #[serde(default)]
    pub(crate) folder: Option<FolderFacet>,
    #[serde(default)]
    pub(crate) file: Option<serde_json::Value>,
}

#[derive(Clone, Debug, Deserialize)]
pub(crate) struct FolderFacet {
    #[serde(default, rename = "childCount")]
    pub(crate) child_count: u64,
}

#[derive(Deserialize)]
struct Page {
    value: Vec<DriveItem>,
    #[serde(rename = "@odata.nextLink")]
    next: Option<String>,
}

#[derive(Deserialize)]
struct Drive {
    owner: Option<Owner>,
}

#[derive(Deserialize)]
struct Owner {
    user: Option<Identity>,
}

#[derive(Deserialize)]
struct Identity {
    #[serde(rename = "displayName")]
    display_name: Option<String>,
}

#[derive(Deserialize)]
struct TokenRefusal {
    error: Option<String>,
}

pub(crate) struct OneDrive {
    app: EntraApp,
    endpoints: OneDriveEndpoints,
    redirect: Url,
    http: reqwest::Client,
}

impl OneDrive {
    pub(crate) fn new(
        app: EntraApp,
        endpoints: OneDriveEndpoints,
        redirect: Url,
    ) -> Result<Self, reqwest::Error> {
        Ok(Self {
            app,
            endpoints,
            redirect,
            http: reqwest::Client::builder()
                .connect_timeout(CONNECT_TIMEOUT)
                .build()?,
        })
    }

    fn login(&self, last: &str) -> Result<Url, DriveError> {
        let mut url = self.endpoints.login.clone();
        url.path_segments_mut()
            .map_err(|()| DriveError::Upstream("the sign-in address is not usable".to_owned()))?
            .pop_if_empty()
            .extend([self.app.tenant.as_str(), "oauth2", "v2.0", last]);
        Ok(url)
    }

    fn graph(&self, segments: &[&str]) -> Result<Url, DriveError> {
        let mut url = self.endpoints.graph.clone();
        url.path_segments_mut()
            .map_err(|()| DriveError::Upstream("the Graph address is not usable".to_owned()))?
            .pop_if_empty()
            .extend(segments);
        Ok(url)
    }

    pub(crate) fn authorize_url(&self, state: &str, challenge: &str) -> Result<Url, DriveError> {
        let mut url = self.login("authorize")?;
        url.query_pairs_mut()
            .append_pair("client_id", &self.app.client_id)
            .append_pair("response_type", "code")
            .append_pair("redirect_uri", self.redirect.as_str())
            .append_pair("response_mode", "query")
            .append_pair("scope", SCOPE)
            .append_pair("state", state)
            .append_pair("code_challenge", challenge)
            .append_pair("code_challenge_method", "S256");
        Ok(url)
    }

    pub(crate) async fn redeem(&self, code: &str, verifier: &str) -> Result<Tokens, DriveError> {
        self.token(&[
            ("grant_type", "authorization_code"),
            ("code", code),
            ("redirect_uri", self.redirect.as_str()),
            ("code_verifier", verifier),
        ])
        .await
    }

    pub(crate) async fn refresh(&self, refresh_token: &str) -> Result<Tokens, DriveError> {
        self.token(&[
            ("grant_type", "refresh_token"),
            ("refresh_token", refresh_token),
        ])
        .await
    }

    async fn token(&self, grant: &[(&str, &str)]) -> Result<Tokens, DriveError> {
        let mut form: Vec<(&str, &str)> = vec![
            ("client_id", self.app.client_id.as_str()),
            ("client_secret", self.app.client_secret.expose()),
            ("scope", SCOPE),
        ];
        form.extend_from_slice(grant);
        let response = self
            .http
            .post(self.login("token")?)
            .timeout(CALL_TIMEOUT)
            .form(&form)
            .send()
            .await?;
        if response.status().is_success() {
            return Ok(response.json().await?);
        }
        let status = response.status();
        let refusal: Option<TokenRefusal> = response.json().await.ok();
        match refusal.and_then(|refusal| refusal.error).as_deref() {
            Some("invalid_grant" | "interaction_required" | "consent_required") => {
                Err(DriveError::Expired)
            }
            Some(code) => Err(DriveError::Upstream(format!(
                "the sign-in service answered {status} ({code})"
            ))),
            None => Err(DriveError::Upstream(format!(
                "the sign-in service answered {status}"
            ))),
        }
    }

    async fn get<T: for<'de> Deserialize<'de>>(
        &self,
        url: Url,
        access: &str,
    ) -> Result<T, DriveError> {
        let response = self
            .http
            .get(url)
            .bearer_auth(access)
            .timeout(CALL_TIMEOUT)
            .send()
            .await?;
        match response.status() {
            status if status.is_success() => Ok(response.json().await?),
            StatusCode::UNAUTHORIZED => Err(DriveError::Expired),
            StatusCode::NOT_FOUND => Err(DriveError::Missing),
            status => Err(DriveError::Upstream(format!("Graph answered {status}"))),
        }
    }

    pub(crate) async fn drive_owner(&self, access: &str) -> Result<String, DriveError> {
        let drive: Drive = self.get(self.graph(&["me", "drive"])?, access).await?;
        Ok(drive
            .owner
            .and_then(|owner| owner.user)
            .and_then(|user| user.display_name)
            .unwrap_or_else(|| "your OneDrive".to_owned()))
    }

    pub(crate) async fn item(&self, access: &str, id: &str) -> Result<DriveItem, DriveError> {
        self.get(self.graph(&["me", "drive", "items", id])?, access)
            .await
    }

    pub(crate) async fn children(
        &self,
        access: &str,
        folder: Option<&str>,
    ) -> Result<Vec<DriveItem>, DriveError> {
        let mut url = match folder {
            Some(id) => self.graph(&["me", "drive", "items", id, "children"])?,
            None => self.graph(&["me", "drive", "root", "children"])?,
        };
        url.query_pairs_mut()
            .append_pair("$top", PAGE_SIZE)
            .append_pair("$select", "id,name,size,folder,file");
        let mut items = Vec::new();
        for _ in 0..MAX_PAGES {
            let page: Page = self.get(url.clone(), access).await?;
            items.extend(page.value);
            match page.next.map(|next| Url::parse(&next)) {
                Some(Ok(next)) if self.on_graph(&next) => url = next,
                Some(_) => {
                    return Err(DriveError::Upstream(
                        "Graph pointed the next page somewhere else".to_owned(),
                    ));
                }
                None => return Ok(items),
            }
        }
        Ok(items)
    }

    fn on_graph(&self, url: &Url) -> bool {
        url.origin() == self.endpoints.graph.origin()
    }

    pub(crate) async fn download(
        &self,
        access: &str,
        id: &str,
    ) -> Result<reqwest::Response, DriveError> {
        let response = self
            .http
            .get(self.graph(&["me", "drive", "items", id, "content"])?)
            .bearer_auth(access)
            .send()
            .await?;
        match response.status() {
            status if status.is_success() => Ok(response),
            StatusCode::UNAUTHORIZED => Err(DriveError::Expired),
            StatusCode::NOT_FOUND => Err(DriveError::Missing),
            status => Err(DriveError::Upstream(format!(
                "Graph answered {status} for a download"
            ))),
        }
    }
}

#[cfg(test)]
mod tests {
    use studio_auth::secret::SecretString;

    use super::EntraApp;

    #[test]
    fn the_tenant_comes_from_an_entra_issuer_only() {
        let app = EntraApp::from_issuer(
            "https://login.microsoftonline.com/7f1c7a4e-1111-4c2b-9a51-3f3c1d2b0a11/v2.0",
            "client",
            SecretString::new("hidden"),
        );
        assert_eq!(
            app.map(|app| app.tenant).as_deref(),
            Some("7f1c7a4e-1111-4c2b-9a51-3f3c1d2b0a11")
        );
        assert!(
            EntraApp::from_issuer(
                "https://accounts.example.org",
                "client",
                SecretString::new("x")
            )
            .is_none()
        );
    }
}
