//! Validation shared by the names and keys that ports accept.

use std::fmt;

use thiserror::Error;

/// A value refused because it breaks the format its type requires.
///
/// ```
/// use studio_ports::gpu::NodeName;
///
/// let refused = NodeName::new("Worker_2").unwrap_err();
/// assert_eq!(refused.kind(), "node name");
/// ```
#[derive(Debug, Clone, PartialEq, Eq, Error)]
#[error("{kind} `{value}` is not valid: {reason}")]
pub struct InvalidValue {
    kind: &'static str,
    value: String,
    reason: &'static str,
}

impl InvalidValue {
    /// Describes why `value`, offered as a `kind`, was refused.
    #[must_use]
    pub fn new(kind: &'static str, value: impl Into<String>, reason: &'static str) -> Self {
        Self {
            kind,
            value: value.into(),
            reason,
        }
    }

    /// The kind of value that was expected, such as "node name".
    #[must_use]
    pub fn kind(&self) -> &'static str {
        self.kind
    }
}

/// Checks that `value` is a DNS label as Kubernetes defines it: one to 63
/// lowercase letters, digits and hyphens, starting and ending with a letter or
/// digit.
///
/// ```
/// use studio_ports::value::require_dns_label;
///
/// assert!(require_dns_label("namespace", "reva-notebooks").is_ok());
/// assert!(require_dns_label("namespace", "-reva").is_err());
/// ```
///
/// # Errors
///
/// Returns [`InvalidValue`] naming `kind` and the rule that `value` breaks.
pub fn require_dns_label(kind: &'static str, value: &str) -> Result<(), InvalidValue> {
    let refuse = |reason| Err(InvalidValue::new(kind, value, reason));
    if value.is_empty() {
        return refuse("it must not be empty");
    }
    if value.len() > 63 {
        return refuse("it must be at most 63 characters");
    }
    if !value
        .bytes()
        .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-')
    {
        return refuse("it may contain only lowercase letters, digits and hyphens");
    }
    if value.starts_with('-') || value.ends_with('-') {
        return refuse("it must start and end with a letter or digit");
    }
    Ok(())
}

/// Checks that `value` is a DNS subdomain as Kubernetes defines it: DNS
/// labels joined by dots, at most 253 characters in all.
///
/// ```
/// use studio_ports::value::require_dns_subdomain;
///
/// assert!(require_dns_subdomain("node name", "worker-2.reva.local").is_ok());
/// assert!(require_dns_subdomain("node name", "worker..2").is_err());
/// ```
///
/// # Errors
///
/// Returns [`InvalidValue`] naming `kind` and the rule that `value` breaks.
pub fn require_dns_subdomain(kind: &'static str, value: &str) -> Result<(), InvalidValue> {
    if value.len() > 253 {
        return Err(InvalidValue::new(
            kind,
            value,
            "it must be at most 253 characters",
        ));
    }
    value
        .split('.')
        .try_for_each(|label| require_dns_label(kind, label))
        .map_err(|_| {
            InvalidValue::new(
                kind,
                value,
                "each dot-separated part must be lowercase letters, digits and inner hyphens",
            )
        })
}

/// Text that must not appear in logs: tokens, codes and verifiers.
///
/// Its `Debug` output hides the content and it has no `Display`.
///
/// ```
/// use studio_ports::value::SecretText;
///
/// let token = SecretText::new("hub-token-value");
/// assert_eq!(format!("{token:?}"), "SecretText(hidden)");
/// assert_eq!(token.expose(), "hub-token-value");
/// ```
#[derive(Clone, PartialEq, Eq)]
pub struct SecretText(String);

impl SecretText {
    /// Wraps `value` so that it is hidden from `Debug` output.
    #[must_use]
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }

    /// Returns the secret, for the one place that must send or compare it.
    #[must_use]
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for SecretText {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str("SecretText(hidden)")
    }
}

macro_rules! text_value {
    ($name:ident) => {
        impl $name {
            /// Returns the value as it is sent to the external system.
            #[must_use]
            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                formatter.write_str(&self.0)
            }
        }
    };
}

pub(crate) use text_value;
