use std::collections::HashMap;

use serde::Serialize;
use studio_auth::persona::Persona;
use studio_auth::user::UserSummary;
use uuid::Uuid;

use crate::store::{EnrolledIn, Teaches};

const PERSONAS: [Persona; 4] = [
    Persona::Student,
    Persona::Faculty,
    Persona::Researcher,
    Persona::Admin,
];

#[derive(Debug, Serialize)]
pub(crate) struct ListedUser {
    #[serde(flatten)]
    pub user: UserSummary,
    pub cohorts: Vec<String>,
}

#[derive(Debug, Serialize)]
pub(crate) struct UserList {
    pub users: Vec<ListedUser>,
}

#[derive(Debug, PartialEq, Eq, Serialize)]
pub(crate) struct Role {
    pub persona: Persona,
    pub permissions: Vec<&'static str>,
}

#[derive(Debug, Serialize)]
pub(crate) struct RoleList {
    pub roles: Vec<Role>,
}

pub(crate) fn roles() -> RoleList {
    RoleList {
        roles: PERSONAS
            .into_iter()
            .map(|persona| Role {
                persona,
                permissions: persona
                    .permissions()
                    .iter()
                    .map(|permission| permission.name())
                    .collect(),
            })
            .collect(),
    }
}

pub(crate) fn people(
    users: Vec<UserSummary>,
    enrolled: Vec<EnrolledIn>,
    taught: Vec<Teaches>,
) -> Vec<ListedUser> {
    let mut by_email: HashMap<String, Vec<String>> = HashMap::new();
    for enrolment in enrolled {
        by_email
            .entry(enrolment.email)
            .or_default()
            .push(enrolment.cohort);
    }
    let mut by_teacher: HashMap<Uuid, Vec<String>> = HashMap::new();
    for teaching in taught {
        by_teacher
            .entry(teaching.faculty_id)
            .or_default()
            .push(teaching.cohort);
    }
    users
        .into_iter()
        .map(|user| {
            let taught = by_teacher.get(&user.id.as_uuid()).into_iter().flatten();
            let enrolled = user
                .email
                .as_ref()
                .and_then(|email| by_email.get(&email.to_lowercase()))
                .into_iter()
                .flatten();
            let cohorts = taught.chain(enrolled).cloned().collect();
            ListedUser { user, cohorts }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};
    use studio_auth::persona::Persona;
    use studio_auth::user::UserSummary;
    use time::OffsetDateTime;

    use super::people;
    use crate::store::EnrolledIn;

    fn user(persona: Persona, email: Option<&str>) -> Result<UserSummary, serde_json::Error> {
        Ok(UserSummary {
            id: serde_json::from_value(json!("0190d1a0-0000-7000-8000-000000000001"))?,
            display_name: "Diya Patel".to_owned(),
            persona,
            email: email.map(str::to_owned),
            username: None,
            created_at: OffsetDateTime::UNIX_EPOCH,
        })
    }

    #[test]
    fn a_student_is_matched_to_their_batch_by_email_in_any_case() -> Result<(), serde_json::Error> {
        let listed = people(
            vec![
                user(Persona::Student, Some("Diya.Patel@Example.edu"))?,
                user(Persona::Student, None)?,
            ],
            vec![EnrolledIn {
                email: "diya.patel@example.edu".to_owned(),
                cohort: "Year 3 Batch 1".to_owned(),
            }],
            Vec::new(),
        );

        let cohorts: Vec<Value> = listed.iter().map(|person| json!(person.cohorts)).collect();
        assert_eq!(cohorts, [json!(["Year 3 Batch 1"]), json!([])]);
        Ok(())
    }
}
