//! The contract of [`IdentityProvider`].

use async_trait::async_trait;

use super::{Checked, ContractViolation, ensure, expect_failure};
use crate::identity::{IdentityError, IdentityProvider, PendingSignIn, SignInCallback, Subject};

/// Plays the person signing in at the provider: a scripted approval for the
/// fake, a recorded login for a real provider.
///
/// ```
/// use async_trait::async_trait;
/// use studio_ports::contract::ContractViolation;
/// use studio_ports::contract::identity::SignInFixture;
/// use studio_ports::fakes::ScriptedIdentityProvider;
/// use studio_ports::identity::{PendingSignIn, SignInCallback, Subject, VerifiedIdentity};
///
/// struct ApproveAsha<'a> {
///     provider: &'a ScriptedIdentityProvider,
///     person: VerifiedIdentity,
/// }
///
/// #[async_trait]
/// impl SignInFixture for ApproveAsha<'_> {
///     fn subject(&self) -> &Subject {
///         &self.person.subject
///     }
///
///     async fn approve(&self, pending: &PendingSignIn) -> Result<SignInCallback, ContractViolation> {
///         Ok(self.provider.approve(pending, self.person.clone()))
///     }
/// }
/// ```
#[async_trait]
pub trait SignInFixture: Send + Sync {
    /// The subject an approved sign-in must yield.
    fn subject(&self) -> &Subject;

    /// Signs in at the provider for `pending` and returns the callback.
    async fn approve(&self, pending: &PendingSignIn) -> Result<SignInCallback, ContractViolation>;
}

/// Runs every identity check against `provider`.
///
/// ```
/// # use async_trait::async_trait;
/// # use studio_ports::contract::ContractViolation;
/// # use studio_ports::contract::identity::{run, SignInFixture};
/// # use studio_ports::fakes::ScriptedIdentityProvider;
/// # use studio_ports::identity::{PendingSignIn, SignInCallback, Subject, VerifiedIdentity};
/// # struct Approve<'a>(&'a ScriptedIdentityProvider, VerifiedIdentity);
/// # #[async_trait]
/// # impl SignInFixture for Approve<'_> {
/// #     fn subject(&self) -> &Subject { &self.1.subject }
/// #     async fn approve(&self, pending: &PendingSignIn) -> Result<SignInCallback, ContractViolation> {
/// #         Ok(self.0.approve(pending, self.1.clone()))
/// #     }
/// # }
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let provider = ScriptedIdentityProvider::new("https://login.example.org/authorize");
/// let person = VerifiedIdentity {
///     subject: Subject::new("entra-object-7")?,
///     name: "Asha Rao".to_owned(),
///     email: None,
///     groups: Vec::new(),
/// };
/// run(&provider, &Approve(&provider, person)).await?;
/// # Ok(())
/// # }
/// ```
///
/// # Errors
///
/// Returns the first check the provider fails.
pub async fn run(
    provider: &dyn IdentityProvider,
    fixture: &dyn SignInFixture,
) -> Result<(), ContractViolation> {
    sign_in_attempts_are_distinct(provider).await?;
    approved_sign_in_yields_subject_once(provider, fixture).await?;
    callback_for_another_attempt_is_refused(provider, fixture).await
}

async fn sign_in_attempts_are_distinct(
    provider: &dyn IdentityProvider,
) -> Result<(), ContractViolation> {
    const CHECK: &str = "sign_in_attempts_are_distinct";
    let first = provider.begin_sign_in().await.during(CHECK)?;
    let second = provider.begin_sign_in().await.during(CHECK)?;
    ensure(first.state != second.state, CHECK, || {
        "two attempts were given the same state".to_owned()
    })?;
    ensure(
        first.verifier != second.verifier && first.nonce != second.nonce,
        CHECK,
        || "two attempts share a PKCE verifier or nonce".to_owned(),
    )?;
    ensure(
        first.authorize_url.contains(first.state.as_str()),
        CHECK,
        || "the authorization URL does not carry the state".to_owned(),
    )
}

async fn approved_sign_in_yields_subject_once(
    provider: &dyn IdentityProvider,
    fixture: &dyn SignInFixture,
) -> Result<(), ContractViolation> {
    const CHECK: &str = "approved_sign_in_yields_subject_once";
    let pending = provider.begin_sign_in().await.during(CHECK)?;
    let callback = fixture.approve(&pending).await?;
    let identity = provider
        .complete_sign_in(&pending, &callback)
        .await
        .during(CHECK)?;
    ensure(identity.subject == *fixture.subject(), CHECK, || {
        format!(
            "signed in as `{}`, expected `{}`",
            identity.subject,
            fixture.subject()
        )
    })?;
    expect_failure(
        CHECK,
        provider.complete_sign_in(&pending, &callback).await,
        "CodeRejected for a reused code",
        |error| matches!(error, IdentityError::CodeRejected(_)),
    )
}

async fn callback_for_another_attempt_is_refused(
    provider: &dyn IdentityProvider,
    fixture: &dyn SignInFixture,
) -> Result<(), ContractViolation> {
    const CHECK: &str = "callback_for_another_attempt_is_refused";
    let approved = provider.begin_sign_in().await.during(CHECK)?;
    let other = provider.begin_sign_in().await.during(CHECK)?;
    let callback = fixture.approve(&approved).await?;
    expect_failure(
        CHECK,
        provider.complete_sign_in(&other, &callback).await,
        "StateMismatch",
        |error| *error == IdentityError::StateMismatch,
    )
}
