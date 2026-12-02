use crate::token::{random_url_safe, sha256_url_safe};

pub struct PkceVerifier(String);

impl PkceVerifier {
    pub fn generate() -> Result<Self, getrandom::Error> {
        random_url_safe().map(Self)
    }

    pub(crate) fn from_stored(value: String) -> Self {
        Self(value)
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn challenge(&self) -> String {
        sha256_url_safe(&self.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn challenge_matches_the_rfc_7636_example() {
        let verifier =
            PkceVerifier::from_stored("dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk".to_owned());

        assert_eq!(
            verifier.challenge(),
            "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM"
        );
    }

    #[test]
    fn generated_verifier_has_the_length_rfc_7636_requires() -> Result<(), getrandom::Error> {
        let verifier = PkceVerifier::generate()?;

        assert!((43..=128).contains(&verifier.as_str().len()));
        assert!(
            verifier
                .as_str()
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"-._~".contains(&byte))
        );
        Ok(())
    }

    #[test]
    fn each_generated_verifier_is_different() -> Result<(), getrandom::Error> {
        assert_ne!(
            PkceVerifier::generate()?.as_str(),
            PkceVerifier::generate()?.as_str()
        );
        Ok(())
    }
}
