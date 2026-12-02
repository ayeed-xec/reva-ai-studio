use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

use serde::Deserialize;

use crate::persona::Persona;

#[derive(Debug, Deserialize)]
#[serde(try_from = "BTreeMap<String, Persona>")]
pub struct GroupMap(BTreeMap<String, Persona>);

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum GroupClaim {
    Listed(Vec<String>),
    TooManyToList,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum UnmappedAccount {
    NoMappedGroup,
    SeveralPersonas(Vec<Persona>),
    TooManyGroups,
}

pub struct Admission {
    groups: GroupMap,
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
    pub fn new(groups: GroupMap, contact: String) -> Self {
        Self { groups, contact }
    }

    pub fn persona_for(&self, claim: &GroupClaim) -> Result<Persona, AccessRefused> {
        self.groups
            .persona_for(claim)
            .map_err(|reason| AccessRefused {
                reason,
                contact: self.contact.clone(),
            })
    }
}

impl GroupMap {
    pub fn persona_for(&self, claim: &GroupClaim) -> Result<Persona, UnmappedAccount> {
        let GroupClaim::Listed(groups) = claim else {
            return Err(UnmappedAccount::TooManyGroups);
        };
        let personas: BTreeSet<Persona> = groups
            .iter()
            .filter_map(|group| self.0.get(group).copied())
            .collect();
        let mut found = personas.into_iter();
        match (found.next(), found.next()) {
            (None, _) => Err(UnmappedAccount::NoMappedGroup),
            (Some(persona), None) => Ok(persona),
            (Some(first), Some(second)) => Err(UnmappedAccount::SeveralPersonas(
                [first, second].into_iter().chain(found).collect(),
            )),
        }
    }
}

impl TryFrom<BTreeMap<String, Persona>> for GroupMap {
    type Error = EmptyGroupMap;

    fn try_from(groups: BTreeMap<String, Persona>) -> Result<Self, Self::Error> {
        if groups.is_empty() {
            Err(EmptyGroupMap)
        } else {
            Ok(Self(groups))
        }
    }
}

#[derive(Debug, thiserror::Error)]
#[error(
    "[identity.groups] maps no group to a persona, so nobody could sign in; add one entry per directory group"
)]
pub struct EmptyGroupMap;

impl fmt::Display for UnmappedAccount {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoMappedGroup => formatter
                .write_str("your account is not in any group that REVA AI Studio gives access to"),
            Self::SeveralPersonas(personas) => {
                let names: Vec<&str> = personas.iter().map(|persona| persona.label()).collect();
                write!(
                    formatter,
                    "your account is in groups for more than one role ({})",
                    names.join(", ")
                )
            }
            Self::TooManyGroups => formatter.write_str(
                "your account is in more groups than the sign-in token can list; \
                 the application registration should send only the groups assigned to it",
            ),
        }
    }
}
