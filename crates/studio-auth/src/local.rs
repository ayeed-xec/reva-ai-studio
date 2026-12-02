use argon2::Argon2;
use argon2::password_hash::rand_core::OsRng;
use argon2::password_hash::{Error, PasswordHash, PasswordHasher, PasswordVerifier, SaltString};

use crate::persona::Persona;
use crate::secret::SecretString;

pub const MIN_PASSWORD_CHARS: usize = 12;

pub struct NewLocalAccount {
    pub username: String,
    pub password: SecretString,
    pub display_name: String,
    pub persona: Persona,
}

pub(crate) fn hash_password(password: &SecretString) -> Result<String, Error> {
    let salt = SaltString::generate(&mut OsRng);
    Argon2::default()
        .hash_password(password.expose().as_bytes(), &salt)
        .map(|hash| hash.to_string())
}

pub(crate) fn password_matches(
    password: &SecretString,
    stored_hash: Option<&str>,
) -> Result<bool, Error> {
    let Some(stored_hash) = stored_hash else {
        hash_password(password)?;
        return Ok(false);
    };
    let parsed = PasswordHash::new(stored_hash)?;
    match Argon2::default().verify_password(password.expose().as_bytes(), &parsed) {
        Ok(()) => Ok(true),
        Err(Error::Password) => Ok(false),
        Err(other) => Err(other),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accepts_the_password_it_hashed() -> Result<(), Error> {
        let password = SecretString::new("correct horse battery");
        let hash = hash_password(&password)?;

        assert!(password_matches(&password, Some(&hash))?);
        Ok(())
    }

    #[test]
    fn refuses_a_different_password() -> Result<(), Error> {
        let hash = hash_password(&SecretString::new("correct horse battery"))?;

        assert!(!password_matches(
            &SecretString::new("correct horse staple"),
            Some(&hash)
        )?);
        Ok(())
    }

    #[test]
    fn refuses_when_no_account_exists() -> Result<(), Error> {
        assert!(!password_matches(
            &SecretString::new("correct horse battery"),
            None
        )?);
        Ok(())
    }

    #[test]
    fn stores_argon2id_hashes() -> Result<(), Error> {
        let hash = hash_password(&SecretString::new("correct horse battery"))?;

        assert!(hash.starts_with("$argon2id$"));
        Ok(())
    }
}
