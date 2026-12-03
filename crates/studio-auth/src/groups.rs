use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::Deserialize;

use crate::roles::RoleKey;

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
    NoMappedGroup,
    TooManyGroups,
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

    pub fn roles_for(&self, claim: &GroupClaim) -> Result<BTreeSet<RoleKey>, AccessRefused> {
        let Some(groups) = &self.groups else {
            return Ok(BTreeSet::new());
        };
        groups.roles_for(claim).map_err(|reason| AccessRefused {
            reason,
            contact: self.contact.clone(),
        })
    }

    pub fn groups(&self) -> Option<&GroupMap> {
        self.groups.as_ref()
    }
}

impl GroupMap {
    pub fn roles_for(&self, claim: &GroupClaim) -> Result<BTreeSet<RoleKey>, UnmappedAccount> {
        let GroupClaim::Listed(groups) = claim else {
            return Err(UnmappedAccount::TooManyGroups);
        };
        let roles: BTreeSet<RoleKey> = groups
            .iter()
            .filter_map(|group| self.0.get(group).cloned())
            .collect();
        if roles.is_empty() {
            Err(UnmappedAccount::NoMappedGroup)
        } else {
            Ok(roles)
        }
    }

    pub fn mappings(&self) -> impl Iterator<Item = (&str, &RoleKey)> {
        self.0.iter().map(|(group, role)| (group.as_str(), role))
    }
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
            Self::NoMappedGroup => formatter
                .write_str("your account is not in any group that REVA AI Studio gives access to"),
            Self::TooManyGroups => formatter.write_str(
                "your account is in more groups than the sign-in token can list; \
                 the application registration should send only the groups assigned to it",
            ),
        }
    }
}
