use std::collections::HashSet;

use async_trait::async_trait;
use sqlx::PgPool;
use studio_auth::roles::RoleId;
use studio_auth::user::UserSummary;
use studio_booking::aidaptiv::{AccountError, ClusterAccount, ClusterAccounts, Standing};
use studio_cluster::rancher::{RancherClient, User};
use studio_clusterops::{cluster_username, is_active};
use studio_plugin::{Permission, UserId};

pub struct RancherAccounts {
    pool: PgPool,
    rancher: RancherClient,
}

impl RancherAccounts {
    pub fn new(pool: PgPool, rancher: RancherClient) -> Self {
        Self { pool, rancher }
    }
}

#[async_trait]
impl ClusterAccounts for RancherAccounts {
    async fn standing(&self, holder: UserId) -> Result<Standing, AccountError> {
        let everyone = studio_auth::service::users(&self.pool)
            .await
            .map_err(|error| AccountError::Unavailable(error.to_string()))?;
        let research =
            studio_auth::service::roles_granting(&self.pool, Permission::COMPUTE_RESEARCH)
                .await
                .map_err(|error| AccountError::Unavailable(error.to_string()))?;
        if researcher(&everyone, holder, &research).is_none() {
            return Ok(Standing::NotResearcher);
        }
        let Some(username) = research_username(&everyone, holder, &research) else {
            return Ok(Standing::NoClusterAccess);
        };
        let rancher = self
            .rancher
            .users(Some(&username))
            .await
            .map_err(|error| AccountError::Unavailable(error.to_string()))?;
        Ok(standing(&username, &rancher))
    }
}

fn researcher<'a>(
    everyone: &'a [UserSummary],
    holder: UserId,
    research: &HashSet<RoleId>,
) -> Option<&'a UserSummary> {
    everyone.iter().find(|person| {
        person.id.as_uuid() == holder.as_uuid()
            && person.disabled_at.is_none()
            && person.holds_any(research)
    })
}

fn research_username(
    everyone: &[UserSummary],
    holder: UserId,
    research: &HashSet<RoleId>,
) -> Option<String> {
    let person = researcher(everyone, holder, research)?;
    let username = cluster_username(person)?;
    let shared = everyone.iter().any(|other| {
        other.id != person.id && cluster_username(other).as_deref() == Some(username.as_str())
    });
    (!shared).then_some(username)
}

fn standing(username: &str, rancher: &[User]) -> Standing {
    rancher
        .iter()
        .find(|user| user.username.as_deref() == Some(username) && is_active(user))
        .map_or(Standing::NoClusterAccess, |user| {
            Standing::Ready(ClusterAccount {
                rancher_user: user.id.clone(),
                username: username.to_owned(),
            })
        })
}

#[cfg(test)]
mod tests {
    use studio_auth::roles::{HeldRole, RoleKey};
    use time::OffsetDateTime;
    use uuid::Uuid;

    use super::*;

    type TestResult = Result<(), Box<dyn std::error::Error>>;

    fn person(email: &str, role: &str) -> Result<UserSummary, Box<dyn std::error::Error>> {
        Ok(UserSummary {
            id: studio_auth::user::UserId::from_uuid(Uuid::now_v7()),
            display_name: email.to_owned(),
            roles: vec![HeldRole {
                id: RoleId::from_uuid(Uuid::now_v7()),
                key: RoleKey::try_from(role.to_owned())?,
                name: role.to_owned(),
            }],
            email: Some(email.to_owned()),
            username: None,
            created_at: OffsetDateTime::UNIX_EPOCH,
            signed_in_at: None,
            disabled_at: None,
        })
    }

    fn research(people: &[&UserSummary]) -> HashSet<RoleId> {
        people
            .iter()
            .flat_map(|person| person.roles.iter().map(|role| role.id))
            .collect()
    }

    fn holder(person: &UserSummary) -> UserId {
        UserId::from_uuid(person.id.as_uuid())
    }

    fn rancher(id: &str, username: &str, enabled: bool) -> User {
        User {
            id: id.to_owned(),
            username: Some(username.to_owned()),
            name: None,
            enabled: Some(enabled),
            principal_ids: Vec::new(),
        }
    }

    #[test]
    fn a_researcher_with_an_active_rancher_account_gets_its_user_id() -> TestResult {
        let priya = person("Priya@reva.edu.in", "researcher")?;
        let everyone = [priya.clone()];

        assert_eq!(
            research_username(&everyone, holder(&priya), &research(&[&priya])).as_deref(),
            Some("priya")
        );
        assert_eq!(
            standing("priya", &[rancher("u-priya1", "priya", true)]),
            Standing::Ready(ClusterAccount {
                rancher_user: "u-priya1".to_owned(),
                username: "priya".to_owned(),
            })
        );
        assert_eq!(
            standing("priya", &[rancher("u-priya1", "priya", false)]),
            Standing::NoClusterAccess
        );
        assert_eq!(standing("priya", &[]), Standing::NoClusterAccess);
        Ok(())
    }

    #[test]
    fn people_without_research_compute_are_never_offered_aidaptiv() -> TestResult {
        let student = person("asha@reva.edu.in", "student")?;
        let everyone = [student.clone()];

        assert!(researcher(&everyone, holder(&student), &HashSet::new()).is_none());
        Ok(())
    }

    #[test]
    fn two_people_who_would_share_a_cluster_account_get_none() -> TestResult {
        let first = person("ravi@reva.edu.in", "researcher")?;
        let second = person("ravi@alumni.reva.edu.in", "faculty")?;
        let research = research(&[&first, &second]);
        let everyone = [first.clone(), second];

        assert!(researcher(&everyone, holder(&first), &research).is_some());
        assert!(research_username(&everyone, holder(&first), &research).is_none());
        Ok(())
    }
}
