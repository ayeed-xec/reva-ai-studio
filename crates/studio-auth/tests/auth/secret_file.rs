use studio_auth::secret::{SecretFileError, SecretString};

use crate::support::{TestResult, write_file};

#[test]
fn reads_a_secret_without_its_trailing_newline() -> TestResult {
    let path = write_file("fixture-value\n", 0o600)?;

    let secret = SecretString::from_file(&path)?;

    assert_eq!(secret.expose(), "fixture-value");
    Ok(())
}

#[test]
fn refuses_a_secret_file_every_user_can_read() -> TestResult {
    let path = write_file("fixture-value", 0o644)?;

    let error = SecretString::from_file(&path).err();

    assert!(matches!(
        error,
        Some(SecretFileError::ReadableByEveryone { .. })
    ));
    Ok(())
}

#[test]
fn refuses_an_empty_secret_file() -> TestResult {
    let path = write_file("\n", 0o600)?;

    let error = SecretString::from_file(&path).err();

    assert!(matches!(error, Some(SecretFileError::Empty { .. })));
    Ok(())
}

#[test]
fn names_the_missing_file() {
    let path = std::env::temp_dir().join("studio-auth-missing-secret");

    let message = SecretString::from_file(&path)
        .err()
        .map(|error| error.to_string())
        .unwrap_or_default();

    assert!(message.contains("studio-auth-missing-secret"), "{message}");
}
