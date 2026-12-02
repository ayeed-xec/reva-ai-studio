//! Behaviour every adapter of a port must show, as suites that the fakes run
//! in this crate's tests and the real adapters run against recorded fixtures.
//!
//! Each suite is a `run` function that stops at the first broken check and
//! returns it as a [`ContractViolation`] naming the check.

pub mod blobs;
pub mod identity;
pub mod inference;
pub mod metrics;
pub mod notebooks;
pub mod notifier;

use std::fmt::{Debug, Display};

use thiserror::Error;

/// A check of a contract suite that the adapter under test failed.
///
/// ```
/// use studio_ports::contract::ContractViolation;
///
/// let violation = ContractViolation::new("stored_bytes_read_back", "read 3 bytes, stored 4");
/// assert_eq!(violation.check(), "stored_bytes_read_back");
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("contract check `{check}` failed: {detail}")]
pub struct ContractViolation {
    check: &'static str,
    detail: String,
}

impl ContractViolation {
    /// Records that `check` failed, and how.
    #[must_use]
    pub fn new(check: &'static str, detail: impl Into<String>) -> Self {
        Self {
            check,
            detail: detail.into(),
        }
    }

    /// The name of the failed check.
    #[must_use]
    pub fn check(&self) -> &'static str {
        self.check
    }
}

/// Turns the error of a call made during a check into a violation of it.
///
/// ```
/// use studio_ports::contract::{Checked, ContractViolation};
///
/// let failed: Result<(), String> = Err("connection refused".to_owned());
/// let violation = failed.during("model_list_is_readable").unwrap_err();
/// assert_eq!(violation.check(), "model_list_is_readable");
/// ```
pub trait Checked<T> {
    /// Maps an error to a violation of `check`, keeping its message.
    ///
    /// # Errors
    ///
    /// Returns a [`ContractViolation`] when `self` is an error.
    fn during(self, check: &'static str) -> Result<T, ContractViolation>;
}

impl<T, E: Display> Checked<T> for Result<T, E> {
    fn during(self, check: &'static str) -> Result<T, ContractViolation> {
        self.map_err(|error| ContractViolation::new(check, error.to_string()))
    }
}

/// Fails `check` with `detail` unless `holds`.
///
/// ```
/// use studio_ports::contract::ensure;
///
/// assert!(ensure(2 + 2 == 4, "arithmetic_holds", || "2 + 2 was not 4".to_owned()).is_ok());
/// ```
///
/// # Errors
///
/// Returns a [`ContractViolation`] when `holds` is false.
pub fn ensure(
    holds: bool,
    check: &'static str,
    detail: impl FnOnce() -> String,
) -> Result<(), ContractViolation> {
    if holds {
        Ok(())
    } else {
        Err(ContractViolation::new(check, detail()))
    }
}

/// Passes `check` only when `result` failed with an error that `matches`
/// accepts; `expected` describes that error for the violation message.
///
/// ```
/// use studio_ports::contract::expect_failure;
///
/// let refused: Result<(), &str> = Err("already exists");
/// let outcome = expect_failure("duplicate_is_refused", refused, "AlreadyExists", |error| {
///     *error == "already exists"
/// });
/// assert!(outcome.is_ok());
/// ```
///
/// # Errors
///
/// Returns a [`ContractViolation`] when `result` succeeded or failed with
/// another error.
pub fn expect_failure<T, E: Debug>(
    check: &'static str,
    result: Result<T, E>,
    expected: &str,
    matches: impl FnOnce(&E) -> bool,
) -> Result<(), ContractViolation> {
    match result {
        Err(error) if matches(&error) => Ok(()),
        Err(error) => Err(ContractViolation::new(
            check,
            format!("expected {expected}, got {error:?}"),
        )),
        Ok(_) => Err(ContractViolation::new(
            check,
            format!("expected {expected}, but the call succeeded"),
        )),
    }
}
