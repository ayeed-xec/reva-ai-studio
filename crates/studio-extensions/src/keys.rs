use std::path::{Path, PathBuf};

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use ring::digest::{SHA256, digest};
use ring::hmac;
use ring::rand::{SecureRandom, SystemRandom};
use ring::signature::Ed25519KeyPair;
use serde::Deserialize;
use studio_auth::secret::{SecretFileError, SecretString};
use studio_extension::token::{Claims, KeySet, public_jwk, sign_request_token};
use uuid::Uuid;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SigningKeyConfig {
    pub kid: String,
    pub seed_file: PathBuf,
}

#[derive(Debug, thiserror::Error)]
pub enum KeyError {
    #[error(transparent)]
    File(#[from] SecretFileError),
    #[error("{} must hold 64 hexadecimal digits (32 random bytes)", path.display())]
    NotHex { path: PathBuf },
    #[error("extensions.signing_keys is empty; list at least one key")]
    NoSigningKey,
    #[error("the extension signing key {kid} could not be used")]
    Unusable { kid: String },
    #[error("the request token could not be encoded: {0}")]
    Encode(#[from] serde_json::Error),
    #[error("the system random number generator failed")]
    Random,
}

pub struct SigningKeys {
    keys: Vec<(String, Ed25519KeyPair)>,
}

impl SigningKeys {
    pub fn load(configs: &[SigningKeyConfig]) -> Result<Self, KeyError> {
        let keys = configs
            .iter()
            .map(|config| {
                let seed = read_hex_seed(&config.seed_file)?;
                Self::pair(&config.kid, &seed)
            })
            .collect::<Result<Vec<_>, _>>()?;
        if keys.is_empty() {
            return Err(KeyError::NoSigningKey);
        }
        Ok(Self { keys })
    }

    pub fn from_seed(kid: &str, seed: &[u8; 32]) -> Result<Self, KeyError> {
        Ok(Self {
            keys: vec![Self::pair(kid, seed)?],
        })
    }

    fn pair(kid: &str, seed: &[u8]) -> Result<(String, Ed25519KeyPair), KeyError> {
        Ed25519KeyPair::from_seed_unchecked(seed)
            .map(|pair| (kid.to_owned(), pair))
            .map_err(|_| KeyError::Unusable {
                kid: kid.to_owned(),
            })
    }

    pub fn sign(&self, claims: &Claims) -> Result<String, KeyError> {
        let (kid, key) = self.keys.first().ok_or(KeyError::NoSigningKey)?;
        Ok(sign_request_token(key, kid, claims)?)
    }

    pub fn key_set(&self) -> KeySet {
        KeySet {
            keys: self
                .keys
                .iter()
                .map(|(kid, key)| public_jwk(key, kid))
                .collect(),
        }
    }
}

pub struct InstallationSecrets {
    key: hmac::Key,
    random: SystemRandom,
}

impl InstallationSecrets {
    pub fn load(path: &Path) -> Result<Self, KeyError> {
        Ok(Self::new(&read_hex_seed(path)?))
    }

    pub fn new(seed: &[u8]) -> Self {
        Self {
            key: hmac::Key::new(hmac::HMAC_SHA256, seed),
            random: SystemRandom::new(),
        }
    }

    pub fn webhook_secret(&self, installation: Uuid) -> String {
        let tag = hmac::sign(
            &self.key,
            format!("webhook-secret:{installation}").as_bytes(),
        );
        URL_SAFE_NO_PAD.encode(tag.as_ref())
    }

    pub fn new_token(&self) -> Result<String, KeyError> {
        let mut bytes = [0_u8; 32];
        self.random.fill(&mut bytes).map_err(|_| KeyError::Random)?;
        Ok(URL_SAFE_NO_PAD.encode(bytes))
    }
}

pub fn token_hash(token: &str) -> Vec<u8> {
    digest(&SHA256, token.as_bytes()).as_ref().to_vec()
}

fn read_hex_seed(path: &Path) -> Result<[u8; 32], KeyError> {
    let secret = SecretString::from_file(path)?;
    let mut seed = [0_u8; 32];
    hex::decode_to_slice(secret.expose().trim(), &mut seed).map_err(|_| KeyError::NotHex {
        path: path.to_owned(),
    })?;
    Ok(seed)
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::fs;
    use std::os::unix::fs::PermissionsExt;

    use serde_json::Value;
    use studio_extension::token::{Claims, KeySet, Persona, TokenVerifier};
    use uuid::Uuid;

    use super::{InstallationSecrets, SigningKeyConfig, SigningKeys};

    const VECTORS: &str =
        include_str!("../../../spec/plugin-protocol/v1/conformance/request-tokens.json");

    fn claims(issuer: &str, audience: &str, permissions: &[&str], now: i64) -> Claims {
        Claims {
            iss: issuer.to_owned(),
            aud: audience.to_owned(),
            sub: Uuid::nil().to_string(),
            installation_id: Uuid::nil().to_string(),
            persona: Persona::Student,
            permissions: permissions.iter().map(|name| (*name).to_owned()).collect(),
            jti: Uuid::now_v7().to_string(),
            iat: now,
            exp: now + 60,
        }
    }

    #[test]
    fn signs_tokens_that_verify_against_the_conformance_key_set() -> Result<(), Box<dyn Error>> {
        let vectors: Value = serde_json::from_str(VECTORS)?;
        let mut seed = [0_u8; 32];
        hex::decode_to_slice(
            vectors["signing_key_seed_hex"].as_str().unwrap_or_default(),
            &mut seed,
        )?;
        let key_set: KeySet = serde_json::from_value(vectors["jwks"].clone())?;
        let verifier = TokenVerifier::new(
            vectors["verifier"]["issuer"].as_str().unwrap_or_default(),
            vectors["verifier"]["audience"].as_str().unwrap_or_default(),
            ["shell.navigate", "people.list_users"],
            &key_set,
        );
        let keys = SigningKeys::from_seed("conformance", &seed)?;

        let token = keys.sign(&claims(
            "https://studio.test",
            "hello",
            &["shell.navigate"],
            1_798_761_600,
        ))?;

        assert_eq!(keys.key_set(), key_set);
        assert!(verifier.verify(&token, 1_798_761_600).is_ok());
        Ok(())
    }

    #[test]
    fn publishes_every_listed_key_and_signs_with_the_first() -> Result<(), Box<dyn Error>> {
        let dir = std::env::temp_dir().join(format!("studio-extension-keys-{}", Uuid::now_v7()));
        fs::create_dir(&dir)?;
        let mut configs = Vec::new();
        for (kid, byte) in [("2027-01", "11"), ("2026-12", "22")] {
            let path = dir.join(kid);
            fs::write(&path, byte.repeat(32))?;
            fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
            configs.push(SigningKeyConfig {
                kid: kid.to_owned(),
                seed_file: path,
            });
        }

        let keys = SigningKeys::load(&configs)?;
        let token = keys.sign(&claims("https://studio.test", "hello", &[], 100))?;
        let key_set = keys.key_set();
        let only_old = KeySet {
            keys: key_set.keys.iter().skip(1).cloned().collect(),
        };
        fs::remove_dir_all(&dir)?;

        assert_eq!(
            key_set
                .keys
                .iter()
                .map(|key| key.kid.as_str())
                .collect::<Vec<_>>(),
            ["2027-01", "2026-12"]
        );
        assert!(
            TokenVerifier::new("https://studio.test", "hello", ["shell.navigate"], &key_set)
                .verify(&token, 100)
                .is_ok()
        );
        assert!(
            TokenVerifier::new(
                "https://studio.test",
                "hello",
                ["shell.navigate"],
                &only_old
            )
            .verify(&token, 100)
            .is_err()
        );
        Ok(())
    }

    #[test]
    fn derives_a_different_webhook_secret_for_every_installation() -> Result<(), Box<dyn Error>> {
        let secrets = InstallationSecrets::new(&[3; 32]);
        let first = Uuid::now_v7();

        assert_eq!(secrets.webhook_secret(first), secrets.webhook_secret(first));
        assert_ne!(
            secrets.webhook_secret(first),
            secrets.webhook_secret(Uuid::now_v7())
        );
        assert_ne!(secrets.new_token()?, secrets.new_token()?);
        Ok(())
    }
}
