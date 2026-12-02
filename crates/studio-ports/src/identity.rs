//! Sign-in through an OIDC identity provider using PKCE.

use async_trait::async_trait;
use thiserror::Error;

use crate::value::{InvalidValue, SecretText, text_value};

/// Signs people in by redirecting them to an identity provider and verifying
/// what it sends back.
///
/// The provider owns the protocol detail: it creates the state, nonce and
/// PKCE verifier, builds the authorization URL, exchanges the code and
/// verifies the identity token. The caller keeps the [`PendingSignIn`]
/// between the two steps.
///
/// ```
/// use studio_ports::fakes::ScriptedIdentityProvider;
/// use studio_ports::identity::{IdentityProvider, Subject, VerifiedIdentity};
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let provider = ScriptedIdentityProvider::new("https://login.example.org");
/// let pending = provider.begin_sign_in().await?;
/// let person = VerifiedIdentity {
///     subject: Subject::new("entra-object-7")?,
///     name: "Asha Rao".to_owned(),
///     email: None,
///     groups: Vec::new(),
/// };
/// let callback = provider.approve(&pending, person);
/// let identity = provider.complete_sign_in(&pending, &callback).await?;
/// assert_eq!(identity.subject.as_str(), "entra-object-7");
/// # Ok(())
/// # }
/// ```
#[async_trait]
pub trait IdentityProvider: Send + Sync {
    /// Starts a sign-in attempt and returns where to send the browser.
    async fn begin_sign_in(&self) -> Result<PendingSignIn, IdentityError>;

    /// Finishes the attempt described by `pending` with what the provider
    /// sent back to the redirect URL.
    async fn complete_sign_in(
        &self,
        pending: &PendingSignIn,
        callback: &SignInCallback,
    ) -> Result<VerifiedIdentity, IdentityError>;
}

/// A sign-in attempt waiting for the person to return from the provider.
///
/// ```
/// use studio_ports::fakes::ScriptedIdentityProvider;
/// use studio_ports::identity::IdentityProvider;
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), studio_ports::identity::IdentityError> {
/// let provider = ScriptedIdentityProvider::new("https://login.example.org");
/// let pending = provider.begin_sign_in().await?;
/// assert!(pending.authorize_url.contains(pending.state.as_str()));
/// # Ok(())
/// # }
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PendingSignIn {
    /// The provider URL the browser is redirected to.
    pub authorize_url: String,
    /// The value the provider echoes back, binding the callback to this attempt.
    pub state: SignInState,
    /// The PKCE code verifier, sent only with the code exchange.
    pub verifier: SecretText,
    /// The nonce the identity token must carry.
    pub nonce: SecretText,
}

/// The `state` parameter of an authorization request.
///
/// ```
/// use studio_ports::identity::SignInState;
///
/// let state = SignInState::new("e4b1c0");
/// assert_eq!(state.as_str(), "e4b1c0");
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct SignInState(String);

impl SignInState {
    /// Wraps a state value created by the provider or read from a callback.
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }
}

text_value!(SignInState);

/// What the provider sent to the redirect URL.
///
/// ```
/// use studio_ports::identity::{SignInCallback, SignInState};
/// use studio_ports::value::SecretText;
///
/// let callback = SignInCallback {
///     state: SignInState::new("e4b1c0"),
///     code: SecretText::new("one-time-code"),
/// };
/// assert_eq!(callback.state.as_str(), "e4b1c0");
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SignInCallback {
    /// The `state` query parameter.
    pub state: SignInState,
    /// The `code` query parameter.
    pub code: SecretText,
}

/// A person whose identity token was verified.
///
/// ```
/// use studio_ports::identity::{EmailAddress, GroupId, Subject, VerifiedIdentity};
///
/// let person = VerifiedIdentity {
///     subject: Subject::new("entra-object-7")?,
///     name: "Asha Rao".to_owned(),
///     email: Some(EmailAddress::new("asha.rao@example.org")?),
///     groups: vec![GroupId::new("cse-faculty")?],
/// };
/// assert_eq!(person.groups.len(), 1);
/// # Ok::<(), studio_ports::value::InvalidValue>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VerifiedIdentity {
    /// The provider's stable identifier for the person.
    pub subject: Subject,
    /// The display name from the token.
    pub name: String,
    /// The email claim, when the provider sends one.
    pub email: Option<EmailAddress>,
    /// The group claims, mapped to a persona by configuration.
    pub groups: Vec<GroupId>,
}

/// The provider's stable identifier for a person, the `sub` claim.
///
/// ```
/// use studio_ports::identity::Subject;
///
/// assert!(Subject::new("").is_err());
/// ```
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Subject(String);

impl Subject {
    /// Accepts any non-empty subject.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidValue`] when `value` is empty.
    pub fn new(value: impl Into<String>) -> Result<Self, InvalidValue> {
        non_empty("subject", value).map(Self)
    }
}

text_value!(Subject);

/// One group claim, such as a directory group's object id.
///
/// ```
/// use studio_ports::identity::GroupId;
///
/// let group = GroupId::new("cse-students-2026")?;
/// assert_eq!(group.as_str(), "cse-students-2026");
/// # Ok::<(), studio_ports::value::InvalidValue>(())
/// ```
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct GroupId(String);

impl GroupId {
    /// Accepts any non-empty group claim.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidValue`] when `value` is empty.
    pub fn new(value: impl Into<String>) -> Result<Self, InvalidValue> {
        non_empty("group", value).map(Self)
    }
}

text_value!(GroupId);

/// An email address with one `@` between a non-empty local part and a domain
/// that contains a dot.
///
/// ```
/// use studio_ports::identity::EmailAddress;
///
/// assert!(EmailAddress::new("lab-notices@example.org").is_ok());
/// assert!(EmailAddress::new("lab-notices").is_err());
/// ```
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EmailAddress(String);

impl EmailAddress {
    /// Accepts an address in the shape `local@domain.tld`, without spaces.
    ///
    /// # Errors
    ///
    /// Returns [`InvalidValue`] when `value` does not have that shape.
    pub fn new(value: impl Into<String>) -> Result<Self, InvalidValue> {
        let value = value.into();
        let well_formed = match value.split_once('@') {
            Some((local, domain)) => {
                !local.is_empty()
                    && !domain.contains('@')
                    && domain.contains('.')
                    && !domain.starts_with('.')
                    && !domain.ends_with('.')
                    && !value.contains(char::is_whitespace)
            }
            None => false,
        };
        if well_formed {
            Ok(Self(value))
        } else {
            Err(InvalidValue::new(
                "email address",
                value,
                "it must look like name@example.org",
            ))
        }
    }
}

text_value!(EmailAddress);

fn non_empty(kind: &'static str, value: impl Into<String>) -> Result<String, InvalidValue> {
    let value = value.into();
    if value.trim().is_empty() {
        Err(InvalidValue::new(kind, value, "it must not be empty"))
    } else {
        Ok(value)
    }
}

/// Why a sign-in attempt failed.
///
/// ```
/// use studio_ports::identity::IdentityError;
///
/// let error = IdentityError::StateMismatch;
/// assert!(error.to_string().contains("start signing in again"));
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum IdentityError {
    /// The provider could not be reached.
    #[error("the sign-in service could not be reached ({0}); try again in a few minutes")]
    Unavailable(String),
    /// The callback belongs to a different sign-in attempt.
    #[error("this sign-in response belongs to another attempt; start signing in again")]
    StateMismatch,
    /// The provider refused the code, for example because it was already used.
    #[error("the sign-in service refused the sign-in code ({0}); start signing in again")]
    CodeRejected(String),
    /// The identity token failed verification.
    #[error(
        "the identity token failed verification ({0}); ask IT to check the application registration"
    )]
    TokenInvalid(String),
}
