//! The contract of [`NotebookRuntime`].

use std::num::NonZeroU32;

use super::{Checked, ContractViolation, ensure, expect_failure};
use crate::notebooks::{HubUserName, NotebookError, NotebookRuntime, ServerSpec, ServerState};

const TOKEN_LIFETIME_SECONDS: NonZeroU32 = NonZeroU32::MIN.saturating_add(299);

/// The people and server the notebook suite uses.
///
/// ```
/// use studio_ports::contract::notebooks::NotebookFixture;
/// use studio_ports::notebooks::{HubUserName, ServerSpec};
///
/// let fixture = NotebookFixture {
///     user: HubUserName::new("contract-student")?,
///     missing_user: HubUserName::new("contract-nobody")?,
///     spec: ServerSpec { bundle: None, memory_mib: 512.try_into()?, gpu_gb: None, datasets: Vec::new(), execution_timeout_seconds: None },
/// };
/// # drop(fixture);
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
#[derive(Debug, Clone)]
pub struct NotebookFixture {
    /// A person the suite may create, start and stop a server for.
    pub user: HubUserName,
    /// A name the hub has no account for.
    pub missing_user: HubUserName,
    /// The server the suite starts.
    pub spec: ServerSpec,
}

/// Runs every notebook check against `runtime`, leaving the fixture user's
/// server stopped.
///
/// ```
/// use studio_ports::contract::notebooks::{run, NotebookFixture};
/// use studio_ports::fakes::InMemoryNotebooks;
/// use studio_ports::notebooks::{HubUserName, ServerSpec};
///
/// # #[tokio::main(flavor = "current_thread")]
/// # async fn main() -> Result<(), Box<dyn std::error::Error>> {
/// let fixture = NotebookFixture {
///     user: HubUserName::new("contract-student")?,
///     missing_user: HubUserName::new("contract-nobody")?,
///     spec: ServerSpec { bundle: None, memory_mib: 512.try_into()?, gpu_gb: None, datasets: Vec::new(), execution_timeout_seconds: None },
/// };
/// run(&InMemoryNotebooks::new(), &fixture).await?;
/// # Ok(())
/// # }
/// ```
///
/// # Errors
///
/// Returns the first check the runtime fails.
pub async fn run(
    runtime: &dyn NotebookRuntime,
    fixture: &NotebookFixture,
) -> Result<(), ContractViolation> {
    unknown_user_is_reported(runtime, fixture).await?;
    ensuring_a_user_twice_is_accepted(runtime, fixture).await?;
    starting_twice_keeps_one_server(runtime, fixture).await?;
    stopping_twice_leaves_server_stopped(runtime, fixture).await?;
    issued_token_can_be_revoked_twice(runtime, fixture).await?;
    activity_is_readable(runtime, fixture).await
}

async fn unknown_user_is_reported(
    runtime: &dyn NotebookRuntime,
    fixture: &NotebookFixture,
) -> Result<(), ContractViolation> {
    const CHECK: &str = "unknown_user_is_reported";
    expect_failure(
        CHECK,
        runtime.server_state(&fixture.missing_user).await,
        "UserNotFound",
        |error| matches!(error, NotebookError::UserNotFound(name) if *name == fixture.missing_user),
    )
}

async fn ensuring_a_user_twice_is_accepted(
    runtime: &dyn NotebookRuntime,
    fixture: &NotebookFixture,
) -> Result<(), ContractViolation> {
    const CHECK: &str = "ensuring_a_user_twice_is_accepted";
    runtime.ensure_user(&fixture.user).await.during(CHECK)?;
    runtime.ensure_user(&fixture.user).await.during(CHECK)
}

async fn starting_twice_keeps_one_server(
    runtime: &dyn NotebookRuntime,
    fixture: &NotebookFixture,
) -> Result<(), ContractViolation> {
    const CHECK: &str = "starting_twice_keeps_one_server";
    for _ in 0..2 {
        let state = runtime
            .start_server(&fixture.user, &fixture.spec)
            .await
            .during(CHECK)?;
        ensure(state != ServerState::Stopped, CHECK, || {
            "a started server reported Stopped".to_owned()
        })?;
    }
    let state = runtime.server_state(&fixture.user).await.during(CHECK)?;
    ensure(state != ServerState::Stopped, CHECK, || {
        "the server reads as Stopped right after starting".to_owned()
    })
}

async fn stopping_twice_leaves_server_stopped(
    runtime: &dyn NotebookRuntime,
    fixture: &NotebookFixture,
) -> Result<(), ContractViolation> {
    const CHECK: &str = "stopping_twice_leaves_server_stopped";
    runtime.stop_server(&fixture.user).await.during(CHECK)?;
    runtime.stop_server(&fixture.user).await.during(CHECK)?;
    let state = runtime.server_state(&fixture.user).await.during(CHECK)?;
    ensure(state == ServerState::Stopped, CHECK, || {
        format!("the server reads as {state:?} after stopping")
    })
}

async fn issued_token_can_be_revoked_twice(
    runtime: &dyn NotebookRuntime,
    fixture: &NotebookFixture,
) -> Result<(), ContractViolation> {
    const CHECK: &str = "issued_token_can_be_revoked_twice";
    let token = runtime
        .issue_token(&fixture.user, TOKEN_LIFETIME_SECONDS)
        .await
        .during(CHECK)?;
    ensure(!token.secret.expose().is_empty(), CHECK, || {
        "the hub returned an empty token".to_owned()
    })?;
    runtime
        .revoke_token(&fixture.user, &token.id)
        .await
        .during(CHECK)?;
    runtime
        .revoke_token(&fixture.user, &token.id)
        .await
        .during(CHECK)
}

async fn activity_is_readable(
    runtime: &dyn NotebookRuntime,
    fixture: &NotebookFixture,
) -> Result<(), ContractViolation> {
    const CHECK: &str = "activity_is_readable";
    runtime
        .last_activity(&fixture.user)
        .await
        .during(CHECK)
        .map(|_| ())
}
