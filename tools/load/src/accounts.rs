use std::collections::HashSet;
use std::fmt;
use std::num::NonZeroU32;
use std::path::{Path, PathBuf};

use serde::Deserialize;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct AccountsFile {
    #[serde(default)]
    account: Vec<Account>,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Account {
    pub username: String,
    pub password: Password,
}

#[derive(Clone, Deserialize)]
#[serde(transparent)]
pub struct Password(String);

impl Password {
    pub(crate) fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Password {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("Password(redacted)")
    }
}

#[derive(Debug, thiserror::Error)]
pub enum AccountsError {
    #[error("could not read the accounts file {path}: {source}")]
    Read {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("{path} is not a valid accounts file: {source}")]
    Parse {
        path: PathBuf,
        source: toml::de::Error,
    },
    #[error(
        "{path} holds {found} accounts but the scenario simulates {needed} students; add accounts or lower class_size"
    )]
    TooFew {
        path: PathBuf,
        found: usize,
        needed: NonZeroU32,
    },
    #[error(
        "{path} lists the account {username} more than once; each simulated student needs an account of its own"
    )]
    Repeated { path: PathBuf, username: String },
}

pub fn load(path: &Path, class_size: NonZeroU32) -> Result<Vec<Account>, AccountsError> {
    let text = std::fs::read_to_string(path).map_err(|source| AccountsError::Read {
        path: path.to_owned(),
        source,
    })?;
    parse(&text, path, class_size)
}

pub fn load_all(path: &Path) -> Result<Vec<Account>, AccountsError> {
    let text = std::fs::read_to_string(path).map_err(|source| AccountsError::Read {
        path: path.to_owned(),
        source,
    })?;
    parse_all(&text, path)
}

pub fn parse(
    text: &str,
    path: &Path,
    class_size: NonZeroU32,
) -> Result<Vec<Account>, AccountsError> {
    let accounts = parse_all(text, path)?;
    let needed = usize::try_from(class_size.get()).unwrap_or(usize::MAX);
    if accounts.len() < needed {
        return Err(AccountsError::TooFew {
            path: path.to_owned(),
            found: accounts.len(),
            needed: class_size,
        });
    }
    Ok(accounts.into_iter().take(needed).collect())
}

pub fn parse_all(text: &str, path: &Path) -> Result<Vec<Account>, AccountsError> {
    let file: AccountsFile = toml::from_str(text).map_err(|source| AccountsError::Parse {
        path: path.to_owned(),
        source,
    })?;
    let mut seen = HashSet::new();
    if let Some(repeated) = file
        .account
        .iter()
        .find(|account| !seen.insert(account.username.as_str()))
    {
        return Err(AccountsError::Repeated {
            path: path.to_owned(),
            username: repeated.username.clone(),
        });
    }
    Ok(file.account)
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::num::NonZeroU32;
    use std::path::Path;

    use super::{AccountsError, parse};

    const THREE: &str = r#"
        [[account]]
        username = "student-001"
        password = "first synthetic password"

        [[account]]
        username = "student-002"
        password = "second synthetic password"

        [[account]]
        username = "student-003"
        password = "third synthetic password"
    "#;

    fn size(students: u32) -> Result<NonZeroU32, Box<dyn Error>> {
        Ok(NonZeroU32::new(students).ok_or("a class has at least one student")?)
    }

    #[test]
    fn takes_one_account_per_student_in_file_order() -> Result<(), Box<dyn Error>> {
        let accounts = parse(THREE, Path::new("accounts.toml"), size(2)?)?;

        let usernames: Vec<&str> = accounts
            .iter()
            .map(|account| account.username.as_str())
            .collect();
        assert_eq!(usernames, ["student-001", "student-002"]);
        Ok(())
    }

    #[test]
    fn refuses_a_class_larger_than_the_accounts_file() -> Result<(), Box<dyn Error>> {
        let refused = parse(THREE, Path::new("accounts.toml"), size(60)?);

        assert!(matches!(
            refused,
            Err(AccountsError::TooFew { found: 3, .. })
        ));
        Ok(())
    }

    #[test]
    fn refuses_an_account_listed_twice() -> Result<(), Box<dyn Error>> {
        let text = THREE.replace("student-003", "student-001");

        let refused = parse(&text, Path::new("accounts.toml"), size(2)?);

        assert!(matches!(
            refused,
            Err(AccountsError::Repeated { username, .. }) if username == "student-001"
        ));
        Ok(())
    }

    #[test]
    fn never_prints_a_password() -> Result<(), Box<dyn Error>> {
        let accounts = parse(THREE, Path::new("accounts.toml"), size(1)?)?;

        let printed = format!("{accounts:?}");

        assert!(printed.contains("student-001"));
        assert!(!printed.contains("synthetic"));
        Ok(())
    }
}
