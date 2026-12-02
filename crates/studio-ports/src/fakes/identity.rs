use std::collections::HashMap;
use std::sync::Mutex;

use async_trait::async_trait;

use super::{Faults, lock, opaque_value};
use crate::identity::{
    IdentityError, IdentityProvider, PendingSignIn, SignInCallback, SignInState, VerifiedIdentity,
};
use crate::value::SecretText;

/// An identity provider whose sign-ins are approved by the test itself.
///
/// [`ScriptedIdentityProvider::approve`] plays the person signing in at the
/// provider: it issues a one-time code bound to the attempt's state and PKCE
/// verifier, and the identity to return for it.
///
/// ```
/// use studio_ports::fakes::ScriptedIdentityProvider;
/// use studio_ports::identity::{IdentityError, IdentityProvider};
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() {
/// let provider = ScriptedIdentityProvider::new("https://login.example.org");
/// provider.faults().fail_next_call(IdentityError::Unavailable("offline".to_owned()));
/// assert!(provider.begin_sign_in().await.is_err());
/// # }
/// ```
pub struct ScriptedIdentityProvider {
    authorize_endpoint: String,
    grants: Mutex<HashMap<String, Grant>>,
    faults: Faults<IdentityError>,
}

struct Grant {
    state: SignInState,
    verifier: SecretText,
    identity: VerifiedIdentity,
}

impl ScriptedIdentityProvider {
    /// A provider whose authorization URLs start with `authorize_endpoint`.
    #[must_use]
    pub fn new(authorize_endpoint: impl Into<String>) -> Self {
        Self {
            authorize_endpoint: authorize_endpoint.into(),
            grants: Mutex::new(HashMap::new()),
            faults: Faults::new(),
        }
    }

    /// Signs `identity` in at the provider for `pending` and returns the
    /// callback the provider would redirect back with.
    #[must_use]
    pub fn approve(&self, pending: &PendingSignIn, identity: VerifiedIdentity) -> SignInCallback {
        let code = opaque_value();
        lock(&self.grants).insert(
            code.clone(),
            Grant {
                state: pending.state.clone(),
                verifier: pending.verifier.clone(),
                identity,
            },
        );
        SignInCallback {
            state: pending.state.clone(),
            code: SecretText::new(code),
        }
    }

    /// The latency and failures applied to each call.
    #[must_use]
    pub fn faults(&self) -> &Faults<IdentityError> {
        &self.faults
    }
}

#[async_trait]
impl IdentityProvider for ScriptedIdentityProvider {
    async fn begin_sign_in(&self) -> Result<PendingSignIn, IdentityError> {
        self.faults.admit().await?;
        let state = SignInState::new(opaque_value());
        Ok(PendingSignIn {
            authorize_url: format!(
                "{}?response_type=code&state={state}",
                self.authorize_endpoint
            ),
            state,
            verifier: SecretText::new(opaque_value()),
            nonce: SecretText::new(opaque_value()),
        })
    }

    async fn complete_sign_in(
        &self,
        pending: &PendingSignIn,
        callback: &SignInCallback,
    ) -> Result<VerifiedIdentity, IdentityError> {
        self.faults.admit().await?;
        if callback.state != pending.state {
            return Err(IdentityError::StateMismatch);
        }
        let grant = lock(&self.grants)
            .remove(callback.code.expose())
            .ok_or_else(|| {
                IdentityError::CodeRejected("the code is unknown or was already used".to_owned())
            })?;
        if grant.state != pending.state || grant.verifier != pending.verifier {
            return Err(IdentityError::CodeRejected(
                "the code was issued to another sign-in attempt".to_owned(),
            ));
        }
        Ok(grant.identity)
    }
}
