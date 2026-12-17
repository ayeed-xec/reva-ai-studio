use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::{Deserialize, Serialize};
use sqlx::PgExecutor;
use time::OffsetDateTime;

use crate::roles::RoleKey;
use crate::store;
use crate::user::UserId;

pub const INFERENCE_ONLY: &str = "inference_only";
const RULES: &str = "sign_in.rules";
const DEFAULT_DOMAINS: [&str; 2] = ["reva.edu.in", "race.reva.edu.in"];
const LONGEST_DOMAIN: usize = 253;
const LONGEST_LABEL: usize = 63;
const MOST_DOMAINS: usize = 50;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "Vec<String>", into = "Vec<String>")]
pub struct AcceptedDomains(Vec<String>);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SignInRules {
    pub accepted_domains: AcceptedDomains,
    pub default_role: String,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum InvalidDomain {
    #[error(
        "`{0}` is not an email domain. Enter only the part after the @ sign, such as reva.edu.in."
    )]
    Malformed(String),
    #[error(
        "There are more than {MOST_DOMAINS} accepted email domains. Remove some and save again."
    )]
    TooMany,
}

#[derive(Debug, Deserialize)]
#[serde(try_from = "BTreeMap<String, RoleKey>")]
pub struct GroupMap(BTreeMap<String, RoleKey>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GroupClaim {
    Listed(Vec<String>),
    TooManyToList,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnmappedAccount {
    TooManyGroups,
    EmailNotAccepted(Vec<String>),
    EmailNotConfirmed,
}

pub struct Admission {
    groups: Option<GroupMap>,
    contact: String,
}

#[derive(Debug, thiserror::Error)]
#[error("Sign-in refused: {reason}. Contact {contact} to be given access.")]
pub struct AccessRefused {
    pub reason: UnmappedAccount,
    pub contact: String,
}

impl Admission {
    #[must_use]
    pub fn new(groups: Option<GroupMap>, contact: String) -> Self {
        Self { groups, contact }
    }

    #[must_use]
    pub fn file_groups(&self) -> Option<&GroupMap> {
        self.groups.as_ref()
    }

    pub fn accept_email(
        &self,
        accepted: &AcceptedDomains,
        email: Option<&str>,
        confirmed: bool,
    ) -> Result<(), AccessRefused> {
        let reason = if accepted.is_empty() {
            return Ok(());
        } else if !confirmed {
            UnmappedAccount::EmailNotConfirmed
        } else if email.is_some_and(|email| accepted.accepts(email)) {
            return Ok(());
        } else {
            UnmappedAccount::EmailNotAccepted(accepted.0.clone())
        };
        Err(self.refuse(reason))
    }

    pub fn roles_for(
        &self,
        claim: &GroupClaim,
        stored: Option<&GroupMap>,
    ) -> Result<Option<BTreeSet<RoleKey>>, AccessRefused> {
        stored
            .or(self.groups.as_ref())
            .map(|groups| {
                groups
                    .roles_for(claim)
                    .map_err(|reason| self.refuse(reason))
            })
            .transpose()
    }

    fn refuse(&self, reason: UnmappedAccount) -> AccessRefused {
        AccessRefused {
            reason,
            contact: self.contact.clone(),
        }
    }
}

impl GroupMap {
    pub fn roles_for(&self, claim: &GroupClaim) -> Result<BTreeSet<RoleKey>, UnmappedAccount> {
        let GroupClaim::Listed(groups) = claim else {
            return Err(UnmappedAccount::TooManyGroups);
        };
        Ok(groups
            .iter()
            .filter_map(|group| self.0.get(group).cloned())
            .collect())
    }

    pub fn mappings(&self) -> impl Iterator<Item = (&str, &RoleKey)> {
        self.0.iter().map(|(group, role)| (group.as_str(), role))
    }
}

impl AcceptedDomains {
    #[must_use]
    pub fn accepts(&self, email: &str) -> bool {
        self.0.is_empty()
            || email.split_once('@').is_some_and(|(name, domain)| {
                !name.is_empty()
                    && self
                        .0
                        .iter()
                        .any(|accepted| accepted.eq_ignore_ascii_case(domain))
            })
    }

    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    #[must_use]
    pub fn as_slice(&self) -> &[String] {
        &self.0
    }
}

impl TryFrom<Vec<String>> for AcceptedDomains {
    type Error = InvalidDomain;

    fn try_from(entered: Vec<String>) -> Result<Self, Self::Error> {
        let mut domains: Vec<String> = Vec::new();
        for entry in &entered {
            let trimmed = entry.trim();
            let domain = trimmed
                .strip_prefix('@')
                .unwrap_or(trimmed)
                .to_ascii_lowercase();
            if domain.is_empty() || domains.contains(&domain) {
                continue;
            }
            if !is_domain(&domain) {
                return Err(InvalidDomain::Malformed(trimmed.to_owned()));
            }
            domains.push(domain);
        }
        if domains.len() > MOST_DOMAINS {
            return Err(InvalidDomain::TooMany);
        }
        Ok(Self(domains))
    }
}

impl From<AcceptedDomains> for Vec<String> {
    fn from(domains: AcceptedDomains) -> Self {
        domains.0
    }
}

fn is_domain(domain: &str) -> bool {
    domain.len() <= LONGEST_DOMAIN
        && domain.contains('.')
        && domain.split('.').all(|label| {
            !label.is_empty()
                && label.len() <= LONGEST_LABEL
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .chars()
                    .all(|character| character.is_ascii_alphanumeric() || character == '-')
        })
}

impl Default for SignInRules {
    fn default() -> Self {
        Self {
            accepted_domains: AcceptedDomains(
                DEFAULT_DOMAINS
                    .iter()
                    .map(|domain| (*domain).to_owned())
                    .collect(),
            ),
            default_role: INFERENCE_ONLY.to_owned(),
        }
    }
}

pub async fn rules(executor: impl PgExecutor<'_>) -> Result<SignInRules, sqlx::Error> {
    match store::saved_setting(executor, RULES).await? {
        Some(value) => {
            serde_json::from_value(value).map_err(|error| sqlx::Error::Decode(Box::new(error)))
        }
        None => Ok(SignInRules::default()),
    }
}

pub async fn save_rules(
    executor: impl PgExecutor<'_>,
    rules: &SignInRules,
    by: UserId,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    let value =
        serde_json::to_value(rules).map_err(|error| sqlx::Error::Encode(Box::new(error)))?;
    store::save_setting(executor, RULES, &value, by, now).await
}

pub async fn stored_groups(executor: impl PgExecutor<'_>) -> Result<Option<GroupMap>, sqlx::Error> {
    let groups: BTreeMap<String, RoleKey> =
        store::sign_in_groups(executor).await?.into_iter().collect();
    Ok(GroupMap::try_from(groups).ok())
}

pub async fn map_group(
    executor: impl PgExecutor<'_>,
    group: &str,
    role: &RoleKey,
    by: UserId,
    now: OffsetDateTime,
) -> Result<(), sqlx::Error> {
    store::map_sign_in_group(executor, group, role, by, now).await
}

pub async fn unmap_group(executor: impl PgExecutor<'_>, group: &str) -> Result<bool, sqlx::Error> {
    store::unmap_sign_in_group(executor, group).await
}

impl TryFrom<BTreeMap<String, RoleKey>> for GroupMap {
    type Error = EmptyGroupMap;

    fn try_from(groups: BTreeMap<String, RoleKey>) -> Result<Self, Self::Error> {
        if groups.is_empty() {
            Err(EmptyGroupMap)
        } else {
            Ok(Self(groups))
        }
    }
}

#[derive(Debug, thiserror::Error)]
#[error(
    "[identity.groups] maps no group to a role, so nobody could sign in; add one entry per directory group"
)]
pub struct EmptyGroupMap;

impl fmt::Display for UnmappedAccount {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooManyGroups => formatter.write_str(
                "your account is in more groups than the sign-in token can list; \
                 the application registration should send only the groups assigned to it",
            ),
            Self::EmailNotAccepted(domains) => {
                formatter.write_str("REVA AI Studio accepts only email addresses ending in ")?;
                for (index, domain) in domains.iter().enumerate() {
                    let joiner = match index {
                        0 => "",
                        last if last + 1 == domains.len() => " or ",
                        _ => ", ",
                    };
                    write!(formatter, "{joiner}@{domain}")?;
                }
                Ok(())
            }
            Self::EmailNotConfirmed => formatter.write_str(
                "Microsoft did not confirm the email address of your account, \
                 so REVA AI Studio cannot tell whether it is a university address",
            ),
        }
    }
}
