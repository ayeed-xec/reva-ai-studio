use crate::groups::AccessRefused;
use crate::oidc::OidcError;
use crate::roles::RoleError;

#[derive(Debug, thiserror::Error)]
pub enum AuthError {
    #[error(transparent)]
    AccessRefused(#[from] AccessRefused),
    #[error(
        "Your REVA AI Studio account is disabled. Ask the AI Lab administrators to enable it again."
    )]
    Disabled,
    #[error("The username or password is not correct.")]
    WrongCredentials,
    #[error(
        "This account is paused for 15 minutes after five wrong passwords in a row. Wait, then sign in again; if you have forgotten the password, ask the platform administrator to reset it."
    )]
    TooManyAttempts,
    #[error("You are not signed in, or your session has ended. Sign in again.")]
    NotSignedIn,
    #[error("This sign-in has expired or was already completed. Start signing in again.")]
    SignInExpired,
    #[error(
        "The sign-in response does not match the sign-in this browser started. Start signing in again."
    )]
    SignInMismatch,
    #[error("The identity provider did not complete the sign-in ({0}). Start signing in again.")]
    ProviderDeclined(String),
    #[error(
        "Single sign-on is not turned on. Sign in with your REVA AI Studio username and password."
    )]
    SingleSignOnOff,
    #[error(
        "There is no sign-in test waiting for you. Press Test sign-in on the Sign-in settings page again."
    )]
    NoTrial,
    #[error("Sign-in could not be completed: {0}")]
    Provider(#[from] OidcError),
    #[error("The password must be at least {0} characters long.")]
    PasswordTooShort(usize),
    #[error("The {0} must not be blank.")]
    BlankField(&'static str),
    #[error("A local account with the username `{0}` already exists.")]
    UsernameTaken(String),
    #[error("the database could not complete the request: {0}")]
    Database(#[from] sqlx::Error),
    #[error("the sign-in could not be written to the audit log: {0}")]
    Audit(#[from] studio_db::DbError),
    #[error("the account's role could not be given: {0}")]
    Roles(#[from] RoleError),
    #[error("the operating system's random number source failed: {0}")]
    Randomness(#[from] getrandom::Error),
    #[error("password hashing failed: {0}")]
    PasswordHash(argon2::password_hash::Error),
    #[error("password hashing stopped before it finished: {0}")]
    HashingTask(#[from] tokio::task::JoinError),
}
