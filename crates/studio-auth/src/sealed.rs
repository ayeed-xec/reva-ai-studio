mod store;

use std::fs::OpenOptions;
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};

use async_trait::async_trait;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use ring::aead::{AES_256_GCM, Aad, LessSafeKey, NONCE_LEN, Nonce, UnboundKey};
use sqlx::{PgExecutor, PgPool};
use time::OffsetDateTime;

use crate::secret::{SecretFileError, SecretSource, SecretStamp, SecretString};
use crate::user::UserId;

const KEY_BYTES: usize = 32;

pub struct SealingKey {
    key: LessSafeKey,
    path: PathBuf,
}

pub struct SealedSecrets {
    pool: PgPool,
    key: SealingKey,
}

#[derive(Debug, thiserror::Error)]
pub enum SecretStoreError {
    #[error("the secret-store key: {0}")]
    KeyUnreadable(#[from] SecretFileError),
    #[error(
        "the secret-store key {} is not a key the studio wrote; it must hold 32 random bytes in base64",
        path.display()
    )]
    KeyMalformed { path: PathBuf },
    #[error(
        "the secret-store key {} is missing, but the database holds secrets sealed with a key; restore the key file from the same backup as the database",
        path.display()
    )]
    KeyMissing { path: PathBuf },
    #[error(
        "the secret-store key {} does not open the secrets in the database; restore the key file from the same backup as the database",
        path.display()
    )]
    WrongKey { path: PathBuf },
    #[error("the secret-store key {} could not be created: {source}", path.display())]
    KeyCreate { path: PathBuf, source: io::Error },
    #[error("a secret could not be sealed; nothing was saved")]
    Seal,
    #[error("the secret store could not be reached: {0}")]
    Database(#[from] sqlx::Error),
}

impl SealingKey {
    pub fn load(path: &Path) -> Result<Self, SecretStoreError> {
        let text = SecretString::from_file(path)?;
        let malformed = || SecretStoreError::KeyMalformed {
            path: path.to_owned(),
        };
        let bytes = STANDARD
            .decode(text.expose().trim())
            .map_err(|_| malformed())?;
        if bytes.len() != KEY_BYTES {
            return Err(malformed());
        }
        let key = UnboundKey::new(&AES_256_GCM, &bytes).map_err(|_| malformed())?;
        Ok(Self {
            key: LessSafeKey::new(key),
            path: path.to_owned(),
        })
    }

    pub fn create(path: &Path) -> Result<Self, SecretStoreError> {
        let failed = |source| SecretStoreError::KeyCreate {
            path: path.to_owned(),
            source,
        };
        let mut bytes = [0_u8; KEY_BYTES];
        getrandom::fill(&mut bytes).map_err(|error| failed(io::Error::other(error)))?;
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
            .map_err(failed)?;
        writeln!(file, "{}", STANDARD.encode(bytes)).map_err(failed)?;
        Self::load(path)
    }

    fn seal(&self, name: &str, value: &SecretString) -> Result<Sealed, SecretStoreError> {
        let mut nonce = [0_u8; NONCE_LEN];
        getrandom::fill(&mut nonce).map_err(|_| SecretStoreError::Seal)?;
        let mut sealed = value.expose().as_bytes().to_vec();
        self.key
            .seal_in_place_append_tag(
                Nonce::assume_unique_for_key(nonce),
                Aad::from(name.as_bytes()),
                &mut sealed,
            )
            .map_err(|_| SecretStoreError::Seal)?;
        Ok(Sealed {
            nonce: nonce.to_vec(),
            sealed,
        })
    }

    fn open(&self, name: &str, sealed: Sealed) -> Result<SecretString, SecretStoreError> {
        let wrong_key = || SecretStoreError::WrongKey {
            path: self.path.clone(),
        };
        let nonce = Nonce::try_assume_unique_for_key(&sealed.nonce).map_err(|_| wrong_key())?;
        let mut bytes = sealed.sealed;
        let plain = self
            .key
            .open_in_place(nonce, Aad::from(name.as_bytes()), &mut bytes)
            .map_err(|_| wrong_key())?;
        let text = std::str::from_utf8(plain).map_err(|_| wrong_key())?;
        Ok(SecretString::new(text))
    }

    pub async fn opens_every_secret(
        &self,
        executor: impl PgExecutor<'_>,
    ) -> Result<(), SecretStoreError> {
        for (name, sealed) in store::every_sealed(executor).await? {
            self.open(&name, sealed)?;
        }
        Ok(())
    }
}

pub(crate) struct Sealed {
    pub nonce: Vec<u8>,
    pub sealed: Vec<u8>,
}

impl SealedSecrets {
    #[must_use]
    pub fn with_key(pool: PgPool, key: SealingKey) -> Self {
        Self { pool, key }
    }

    pub async fn open(pool: PgPool, key_file: &Path) -> Result<Self, SecretStoreError> {
        let key = if key_file.exists() {
            SealingKey::load(key_file)?
        } else if store::any_sealed(&pool).await? {
            return Err(SecretStoreError::KeyMissing {
                path: key_file.to_owned(),
            });
        } else {
            tracing::info!(path = %key_file.display(), "created a new secret-store key");
            SealingKey::create(key_file)?
        };
        key.opens_every_secret(&pool).await?;
        Ok(Self { pool, key })
    }
}

#[async_trait]
impl SecretSource for SealedSecrets {
    async fn read(&self, name: &str) -> Result<Option<SecretString>, SecretStoreError> {
        store::sealed(&self.pool, name)
            .await?
            .map(|sealed| self.key.open(name, sealed))
            .transpose()
    }

    async fn stamp(&self, name: &str) -> Result<Option<SecretStamp>, SecretStoreError> {
        Ok(store::stamp(&self.pool, name).await?)
    }

    async fn write(
        &self,
        name: &str,
        value: &SecretString,
        by: UserId,
        now: OffsetDateTime,
    ) -> Result<(), SecretStoreError> {
        let sealed = self.key.seal(name, value)?;
        Ok(store::put(&self.pool, name, &sealed, by, now).await?)
    }

    async fn delete(&self, name: &str) -> Result<(), SecretStoreError> {
        Ok(store::delete(&self.pool, name).await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key_at(directory: &Path, name: &str) -> Result<SealingKey, SecretStoreError> {
        SealingKey::create(&directory.join(name))
    }

    fn scratch() -> io::Result<PathBuf> {
        let directory =
            std::env::temp_dir().join(format!("sealed-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir(&directory)?;
        Ok(directory)
    }

    #[test]
    fn a_sealed_secret_opens_with_the_same_key_and_name() -> Result<(), Box<dyn std::error::Error>>
    {
        let directory = scratch()?;
        let key = key_at(&directory, "key")?;

        let sealed = key.seal("router.student.token", &SecretString::new("fixture-value"))?;
        let opened = key.open("router.student.token", sealed)?;

        assert_eq!(opened.expose(), "fixture-value");
        std::fs::remove_dir_all(directory)?;
        Ok(())
    }

    #[test]
    fn another_key_or_another_name_is_refused() -> Result<(), Box<dyn std::error::Error>> {
        let directory = scratch()?;
        let key = key_at(&directory, "key")?;
        let other = key_at(&directory, "other")?;
        let value = SecretString::new("fixture-value");

        let by_other_key = other.open("cluster.token", key.seal("cluster.token", &value)?);
        let by_other_name = key.open("prometheus.token", key.seal("cluster.token", &value)?);

        assert!(matches!(
            by_other_key,
            Err(SecretStoreError::WrongKey { .. })
        ));
        assert!(matches!(
            by_other_name,
            Err(SecretStoreError::WrongKey { .. })
        ));
        std::fs::remove_dir_all(directory)?;
        Ok(())
    }

    #[test]
    fn a_new_key_file_is_private_to_the_service_user() -> Result<(), Box<dyn std::error::Error>> {
        use std::os::unix::fs::PermissionsExt;
        let directory = scratch()?;
        key_at(&directory, "key")?;

        let mode = std::fs::metadata(directory.join("key"))?
            .permissions()
            .mode();

        assert_eq!(mode & 0o777, 0o600);
        std::fs::remove_dir_all(directory)?;
        Ok(())
    }

    #[test]
    fn a_key_file_that_is_not_a_key_is_refused() -> Result<(), Box<dyn std::error::Error>> {
        use std::os::unix::fs::PermissionsExt;
        let directory = scratch()?;
        let path = directory.join("key");
        std::fs::write(&path, "not a key\n")?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600))?;

        let loaded = SealingKey::load(&path);

        assert!(matches!(loaded, Err(SecretStoreError::KeyMalformed { .. })));
        std::fs::remove_dir_all(directory)?;
        Ok(())
    }
}
