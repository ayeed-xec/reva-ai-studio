use std::time::Duration;

use serde::Serialize;
use serde_json::Value;
use studio_plugin::{Caller, UserId};
use uuid::Uuid;

use crate::domain::{AddonPage, Call, Installation, InstallationState};
use crate::error::ExtensionError;
use crate::keys::token_hash;
use crate::manifest;
use crate::{Extensions, permissions, store};

const MANIFEST_LIMIT: usize = 256 * 1024;
const RECENT_CALLS: i64 = 20;

pub enum ManifestSource {
    Address(String),
    Document(Value),
}

#[derive(Serialize)]
pub struct Credentials {
    host_url: String,
    installation_token: String,
    webhook_secret: String,
}

impl Extensions {
    pub async fn install(
        &self,
        admin: UserId,
        source: ManifestSource,
    ) -> Result<Installation, ExtensionError> {
        let document = match source {
            ManifestSource::Address(address) => self.fetch_manifest(&address).await?,
            ManifestSource::Document(document) => document,
        };
        let manifest = manifest::read(&document).map_err(ExtensionError::InvalidManifest)?;
        let installed: Vec<String> = store::installations(&self.0.pool)
            .await?
            .into_iter()
            .map(|installation| installation.manifest.id)
            .collect();
        if installed.contains(&manifest.id) {
            return Err(ExtensionError::AlreadyInstalled(manifest.id));
        }
        let problems = manifest::host_problems(&manifest, &self.0.core_ids, &installed);
        if !problems.is_empty() {
            return Err(ExtensionError::InvalidManifest(problems));
        }
        let id = Uuid::now_v7();
        let stored = serde_json::to_value(&manifest)?;
        if !store::insert_installation(
            &self.0.pool,
            id,
            &manifest.id,
            &stored,
            admin.as_uuid(),
            self.0.clock.now(),
        )
        .await?
        {
            return Err(ExtensionError::AlreadyInstalled(manifest.id));
        }
        self.installation(id).await
    }

    pub async fn approve(
        &self,
        admin: UserId,
        id: Uuid,
        requested: &[String],
    ) -> Result<(Installation, Credentials), ExtensionError> {
        let installation = self.installation(id).await?;
        if installation.state != InstallationState::WaitingForApproval {
            return Err(ExtensionError::AlreadyApproved);
        }
        if let Some(unknown) = requested
            .iter()
            .find(|name| !installation.manifest.permissions.contains(name))
        {
            return Err(ExtensionError::PermissionNotRequested(unknown.clone()));
        }
        let approved: Vec<String> = installation
            .manifest
            .permissions
            .iter()
            .filter(|name| requested.contains(name))
            .cloned()
            .collect();
        let token = self.0.secrets.new_token()?;
        if !store::approve(
            &self.0.pool,
            id,
            &approved,
            &token_hash(&token),
            admin.as_uuid(),
            self.0.clock.now(),
        )
        .await?
        {
            return Err(ExtensionError::AlreadyApproved);
        }
        let credentials = Credentials {
            host_url: self.0.issuer.clone(),
            installation_token: token,
            webhook_secret: self.0.secrets.webhook_secret(id),
        };
        Ok((self.installation(id).await?, credentials))
    }

    pub async fn switch(&self, id: Uuid, on: bool) -> Result<Installation, ExtensionError> {
        self.installation(id).await?;
        let state = if on {
            InstallationState::On
        } else {
            InstallationState::Off
        };
        if !store::switch(&self.0.pool, id, state, self.0.clock.now()).await? {
            return Err(ExtensionError::NotApproved);
        }
        self.installation(id).await
    }

    pub async fn remove(&self, id: Uuid) -> Result<(), ExtensionError> {
        if store::remove(&self.0.pool, id).await? {
            Ok(())
        } else {
            Err(ExtensionError::InstallationNotFound)
        }
    }

    pub async fn installations(&self) -> Result<Vec<Installation>, ExtensionError> {
        store::installations(&self.0.pool).await
    }

    pub async fn recent_calls(&self, id: Uuid) -> Result<Vec<Call>, ExtensionError> {
        let installation = self.installation(id).await?;
        store::recent_calls(&self.0.pool, &installation.audit_label(), RECENT_CALLS).await
    }

    pub async fn pages_for(&self, caller: &Caller) -> Result<Vec<AddonPage>, ExtensionError> {
        Ok(self
            .installations()
            .await?
            .into_iter()
            .filter(|installation| installation.state == InstallationState::On)
            .flat_map(|installation| {
                let manifest = installation.manifest.clone();
                manifest
                    .pages
                    .into_iter()
                    .filter(|page| {
                        installation.approves(&page.permission)
                            && permissions::permission(&page.permission)
                                .is_some_and(|permission| caller.holds(permission))
                    })
                    .map(|page| AddonPage {
                        extension_id: manifest.id.clone(),
                        extension_name: manifest.name.clone(),
                        label: page.label,
                        section: page.section,
                        path: page.path,
                    })
                    .collect::<Vec<_>>()
            })
            .collect())
    }

    async fn installation(&self, id: Uuid) -> Result<Installation, ExtensionError> {
        store::installation(&self.0.pool, id)
            .await?
            .ok_or(ExtensionError::InstallationNotFound)
    }

    async fn fetch_manifest(&self, address: &str) -> Result<Value, ExtensionError> {
        let unreachable = |error: &dyn std::fmt::Display| {
            ExtensionError::ManifestUnreachable(format!("{address}: {error}"))
        };
        let url = url::Url::parse(address).map_err(|error| unreachable(&error))?;
        if !matches!(url.scheme(), "http" | "https") {
            return Err(unreachable(&"only http and https addresses are fetched"));
        }
        let mut response = self
            .0
            .http
            .get(url)
            .timeout(Duration::from_secs(10))
            .send()
            .await
            .and_then(reqwest::Response::error_for_status)
            .map_err(|error| unreachable(&error))?;
        let mut body = Vec::new();
        while let Some(chunk) = response
            .chunk()
            .await
            .map_err(|error| unreachable(&error))?
        {
            if body.len().saturating_add(chunk.len()) > MANIFEST_LIMIT {
                return Err(unreachable(&"the answer is larger than 256 KiB"));
            }
            body.extend_from_slice(&chunk);
        }
        serde_json::from_slice(&body).map_err(|_| {
            ExtensionError::InvalidManifest(vec![
                "The address did not answer with a JSON add-on description.".to_owned(),
            ])
        })
    }
}
