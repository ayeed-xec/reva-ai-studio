use std::sync::Arc;

use studio_auth::secret::{SecretSource, SecretString};
use studio_auth::user::UserId as AuthUserId;
use studio_plugin::{Caller, PluginState};
use studio_ports::blobs::BlobStore;
use uuid::Uuid;

use crate::api::{Credentials, Failure, Kaggle};
use crate::config::Settings;
use crate::error::KaggleError;
use crate::ports::{DatasetShelf, NotebookFolders};
use crate::store;
use crate::view::{AccountState, AccountView, ConnectDraft};
use crate::{GPU, IMPORT};

pub(crate) type Outcome<T> = Result<T, KaggleError>;

const MAX_USERNAME_CHARS: usize = 64;
const MIN_KEY_CHARS: usize = 8;
const MAX_KEY_CHARS: usize = 200;
const NOT_CONNECTED: &str = "Connect your Kaggle account first, on the Datasets page.";
const KEY_REFUSED: &str = "Kaggle did not accept that username and API key. Check both, or make a new API token on kaggle.com (Settings, API, Create New Token), and try again.";

pub(crate) struct Desk {
    pub(crate) settings: Settings,
    pub(crate) kaggle: Kaggle,
    pub(crate) secrets: Arc<dyn SecretSource>,
    pub(crate) shelf: Arc<dyn DatasetShelf>,
    pub(crate) folders: Arc<dyn NotebookFolders>,
    pub(crate) files: Arc<dyn BlobStore>,
}

pub(crate) struct Connection {
    pub(crate) username: String,
    key: SecretString,
}

impl Connection {
    pub(crate) fn credentials(&self) -> Credentials<'_> {
        Credentials {
            username: &self.username,
            key: self.key.expose(),
        }
    }
}

pub(crate) fn secret_name(owner: Uuid) -> String {
    format!("kaggle.key.{owner}")
}

fn valid_username(username: &str) -> bool {
    !username.is_empty()
        && username.chars().count() <= MAX_USERNAME_CHARS
        && username.chars().all(|character| {
            character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.')
        })
}

fn valid_key(key: &str) -> bool {
    (MIN_KEY_CHARS..=MAX_KEY_CHARS).contains(&key.chars().count())
        && key.chars().all(|character| character.is_ascii_graphic())
}

pub(crate) async fn status(state: &PluginState, caller: &Caller) -> Outcome<AccountView> {
    let account = store::account(state.db.pool(), caller.user().as_uuid()).await?;
    let (state_now, username, connected_at) = match account {
        Some(account) => (
            AccountState::Connected,
            Some(account.username),
            Some(account.connected_at),
        ),
        None => (AccountState::NotConnected, None, None),
    };
    Ok(AccountView {
        state: state_now,
        username,
        connected_at,
        import_on: state.policy().flag(&IMPORT),
        gpu_runs: caller.holds(GPU),
    })
}

pub(crate) async fn connect(
    state: &PluginState,
    desk: &Desk,
    caller: &Caller,
    draft: ConnectDraft,
) -> Outcome<AccountView> {
    let username = draft.username.trim();
    let key = draft.key.trim();
    if !valid_username(username) {
        return Err(KaggleError::Invalid(
            "Enter your Kaggle username: the name in your profile address, kaggle.com/<username>."
                .to_owned(),
        ));
    }
    if !valid_key(key) {
        return Err(KaggleError::Invalid(
            "Enter the API key from your kaggle.json file. It is a long line of letters and digits with no spaces."
                .to_owned(),
        ));
    }
    match desk.kaggle.check(&Credentials { username, key }).await {
        Ok(()) => {}
        Err(Failure::Unauthorised | Failure::Forbidden(_)) => {
            return Err(KaggleError::Invalid(KEY_REFUSED.to_owned()));
        }
        Err(failure) => return Err(failure.into()),
    }
    let owner = caller.user().as_uuid();
    let now = state.clock.now();
    desk.secrets
        .write(
            &secret_name(owner),
            &SecretString::new(key),
            AuthUserId::from_uuid(owner),
            now,
        )
        .await?;
    store::save_account(state.db.pool(), owner, username, now).await?;
    status(state, caller).await
}

pub(crate) async fn disconnect(state: &PluginState, desk: &Desk, caller: &Caller) -> Outcome<()> {
    let owner = caller.user().as_uuid();
    desk.secrets.delete(&secret_name(owner)).await?;
    store::delete_account(state.db.pool(), owner).await?;
    Ok(())
}

pub(crate) async fn connection(
    state: &PluginState,
    desk: &Desk,
    owner: Uuid,
) -> Outcome<Connection> {
    let not_connected = || KaggleError::NotConnected(NOT_CONNECTED.to_owned());
    let account = store::account(state.db.pool(), owner)
        .await?
        .ok_or_else(not_connected)?;
    let key = desk
        .secrets
        .read(&secret_name(owner))
        .await?
        .ok_or_else(not_connected)?;
    Ok(Connection {
        username: account.username,
        key,
    })
}

pub(crate) fn size_text(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["KB", "MB", "GB", "TB"];
    if bytes < 1_024 {
        return format!("{bytes} bytes");
    }
    let mut value = bytes;
    let mut unit = 0;
    while value >= 1_024 * 1_024 && unit + 1 < UNITS.len() {
        value /= 1_024;
        unit += 1;
    }
    let whole = value / 1_024;
    let tenth = (value % 1_024) * 10 / 1_024;
    let name = UNITS.get(unit).copied().unwrap_or("TB");
    if tenth == 0 {
        format!("{whole} {name}")
    } else {
        format!("{whole}.{tenth} {name}")
    }
}

pub(crate) fn unsigned(value: i64) -> u64 {
    u64::try_from(value).unwrap_or(0)
}

pub(crate) fn signed(value: u64) -> i64 {
    i64::try_from(value).unwrap_or(i64::MAX)
}

#[cfg(test)]
mod tests {
    use super::{size_text, valid_key, valid_username};

    #[test]
    fn usernames_and_keys_are_checked_before_asking_kaggle() {
        assert!(valid_username("diya-patel"));
        assert!(valid_username("diya_patel.2"));
        assert!(!valid_username(""));
        assert!(!valid_username("diya patel"));
        assert!(valid_key("0123456789abcdef0123456789abcdef"));
        assert!(!valid_key("short"));
        assert!(!valid_key("has a space in it"));
    }

    #[test]
    fn sizes_read_as_people_say_them() {
        assert_eq!(size_text(512), "512 bytes");
        assert_eq!(size_text(3 * 1_024 * 1_024 * 1_024), "3 GB");
        assert_eq!(size_text(1_536 * 1_024), "1.5 MB");
    }
}
