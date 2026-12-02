use studio_auth::permission::MONITORING_ACKNOWLEDGE;
use studio_auth::permission::{
    BOOKING_BOOK_RESEARCHER_SLICE, BOOKING_BOOK_STUDENT_SLICE, BOOKING_MANAGE, BOOKING_QUEUE_JOB,
    CHAT_USE, FINETUNE_RUN, FINETUNE_RUN_RESEARCH, GATEWAY_CONFIGURE, GATEWAY_USE, GRADING_REVIEW,
    GRADING_SUBMIT, LABS_AUTHOR, LABS_OPEN, LABS_PUBLISH, MONITORING_VIEW, NOTEBOOKS_OPEN,
    NOTIFICATIONS_CONFIGURE, NOTIFICATIONS_SET_PREFERENCES, PEOPLE_APPROVE_REQUEST,
    PEOPLE_ENDORSE_REQUEST, PEOPLE_LIST_USERS, PEOPLE_MANAGE_COHORTS, PEOPLE_REQUEST_COMPUTE,
    PEOPLE_VIEW_OWN_COHORTS, Permission, QUEUE_APPROVE_WINDOW, QUEUE_SUBMIT, RELEASES_VIEW,
    SHELL_NAVIGATE,
};
use studio_auth::persona::Persona::{self, Admin, Faculty, Researcher, Student};

const PERSONAS: [Persona; 4] = [Student, Faculty, Researcher, Admin];

const GRANTS: &[(Permission, &[Persona])] = &[
    (LABS_OPEN, &[Student]),
    (NOTEBOOKS_OPEN, &[Student]),
    (LABS_AUTHOR, &[Faculty]),
    (LABS_PUBLISH, &[Faculty]),
    (GRADING_SUBMIT, &[Student]),
    (GRADING_REVIEW, &[Faculty]),
    (GATEWAY_USE, &[Student]),
    (GATEWAY_CONFIGURE, &[Admin]),
    (BOOKING_BOOK_STUDENT_SLICE, &[Student]),
    (BOOKING_BOOK_RESEARCHER_SLICE, &[Researcher]),
    (BOOKING_QUEUE_JOB, &[Researcher]),
    (BOOKING_MANAGE, &[Admin]),
    (PEOPLE_REQUEST_COMPUTE, &[Student]),
    (PEOPLE_ENDORSE_REQUEST, &[Faculty]),
    (PEOPLE_APPROVE_REQUEST, &[Admin]),
    (FINETUNE_RUN, &[Researcher]),
    (FINETUNE_RUN_RESEARCH, &[Researcher]),
    (QUEUE_SUBMIT, &[Researcher]),
    (QUEUE_APPROVE_WINDOW, &[Admin]),
    (MONITORING_VIEW, &[Admin]),
    (MONITORING_ACKNOWLEDGE, &[Admin]),
    (PEOPLE_LIST_USERS, &[Admin]),
    (studio_auth::permission::ADMIN_CONFIGURE, &[Admin]),
    (studio_auth::permission::ADMIN_VIEW_AUDIT, &[Admin]),
    (PEOPLE_MANAGE_COHORTS, &[Admin]),
    (PEOPLE_VIEW_OWN_COHORTS, &[Faculty]),
    (CHAT_USE, &[Student, Faculty, Admin]),
    (RELEASES_VIEW, &[Student, Faculty, Admin]),
    (SHELL_NAVIGATE, &[Student, Faculty, Researcher, Admin]),
    (
        NOTIFICATIONS_SET_PREFERENCES,
        &[Student, Faculty, Researcher, Admin],
    ),
    (NOTIFICATIONS_CONFIGURE, &[Admin]),
    (studio_auth::permission::CLUSTEROPS_READ, &[Admin]),
    (studio_auth::permission::CLUSTEROPS_WRITE, &[Admin]),
    (studio_auth::permission::CLUSTEROPS_HIGH_RISK, &[Admin]),
];

#[test]
fn each_persona_is_granted_exactly_the_permissions_in_the_table() {
    for (permission, granted_to) in GRANTS {
        for persona in PERSONAS {
            assert_eq!(
                persona.grants(*permission),
                granted_to.contains(&persona),
                "{persona:?} and {}",
                permission.name()
            );
        }
    }
}

#[test]
fn every_permission_a_persona_holds_is_in_the_table() {
    for persona in PERSONAS {
        for permission in persona.permissions() {
            assert!(
                GRANTS.iter().any(|(listed, _)| listed == permission),
                "{} is granted to {persona:?} but missing from the table",
                permission.name()
            );
        }
    }
}

#[test]
fn no_persona_lists_a_permission_twice() {
    for persona in PERSONAS {
        let permissions = persona.permissions();
        for (index, permission) in permissions.iter().enumerate() {
            assert!(!permissions[index + 1..].contains(permission));
        }
    }
}

#[test]
fn permission_names_follow_the_plugin_dot_action_shape() {
    for (permission, _) in GRANTS {
        let (plugin, action) = permission.name().split_once('.').unwrap_or_default();
        assert!(
            !plugin.is_empty() && !action.is_empty(),
            "{}",
            permission.name()
        );
    }
}
