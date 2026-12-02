use serde::{Deserialize, Serialize};

use crate::permission::MONITORING_ACKNOWLEDGE;
use crate::permission::{
    BOOKING_BOOK_RESEARCHER_SLICE, BOOKING_BOOK_STUDENT_SLICE, BOOKING_MANAGE, BOOKING_QUEUE_JOB,
    CHAT_USE, FINETUNE_RUN, FINETUNE_RUN_RESEARCH, GATEWAY_CONFIGURE, GATEWAY_USE, GRADING_REVIEW,
    GRADING_SUBMIT, LABS_AUTHOR, LABS_OPEN, LABS_PUBLISH, MONITORING_VIEW, NOTEBOOKS_OPEN,
    NOTIFICATIONS_CONFIGURE, NOTIFICATIONS_SET_PREFERENCES, PEOPLE_APPROVE_REQUEST,
    PEOPLE_ENDORSE_REQUEST, PEOPLE_LIST_USERS, PEOPLE_MANAGE_COHORTS, PEOPLE_REQUEST_COMPUTE,
    PEOPLE_VIEW_OWN_COHORTS, Permission, QUEUE_APPROVE_WINDOW, QUEUE_SUBMIT, RELEASES_VIEW,
    SHELL_NAVIGATE,
};

#[derive(
    Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, sqlx::Type,
)]
#[serde(rename_all = "lowercase")]
#[sqlx(type_name = "persona", rename_all = "lowercase")]
pub enum Persona {
    Student,
    Faculty,
    Researcher,
    Admin,
}

const STUDENT: &[Permission] = &[
    LABS_OPEN,
    NOTEBOOKS_OPEN,
    GRADING_SUBMIT,
    GATEWAY_USE,
    BOOKING_BOOK_STUDENT_SLICE,
    PEOPLE_REQUEST_COMPUTE,
    SHELL_NAVIGATE,
    CHAT_USE,
    RELEASES_VIEW,
    NOTIFICATIONS_SET_PREFERENCES,
];

const FACULTY: &[Permission] = &[
    LABS_AUTHOR,
    LABS_PUBLISH,
    GRADING_REVIEW,
    PEOPLE_ENDORSE_REQUEST,
    SHELL_NAVIGATE,
    CHAT_USE,
    RELEASES_VIEW,
    PEOPLE_VIEW_OWN_COHORTS,
    NOTIFICATIONS_SET_PREFERENCES,
];

const RESEARCHER: &[Permission] = &[
    BOOKING_BOOK_RESEARCHER_SLICE,
    BOOKING_QUEUE_JOB,
    FINETUNE_RUN,
    FINETUNE_RUN_RESEARCH,
    QUEUE_SUBMIT,
    SHELL_NAVIGATE,
    NOTIFICATIONS_SET_PREFERENCES,
];

const ADMIN: &[Permission] = &[
    BOOKING_MANAGE,
    PEOPLE_APPROVE_REQUEST,
    QUEUE_APPROVE_WINDOW,
    MONITORING_VIEW,
    MONITORING_ACKNOWLEDGE,
    GATEWAY_CONFIGURE,
    SHELL_NAVIGATE,
    CHAT_USE,
    RELEASES_VIEW,
    PEOPLE_LIST_USERS,
    crate::permission::ADMIN_CONFIGURE,
    crate::permission::ADMIN_VIEW_AUDIT,
    PEOPLE_MANAGE_COHORTS,
    NOTIFICATIONS_SET_PREFERENCES,
    NOTIFICATIONS_CONFIGURE,
    crate::permission::CLUSTEROPS_READ,
    crate::permission::CLUSTEROPS_WRITE,
    crate::permission::CLUSTEROPS_HIGH_RISK,
];

impl Persona {
    #[must_use]
    pub fn permissions(self) -> &'static [Permission] {
        match self {
            Self::Student => STUDENT,
            Self::Faculty => FACULTY,
            Self::Researcher => RESEARCHER,
            Self::Admin => ADMIN,
        }
    }

    #[must_use]
    pub fn label(self) -> &'static str {
        match self {
            Self::Student => "Student",
            Self::Faculty => "Faculty",
            Self::Researcher => "Researcher",
            Self::Admin => "Admin",
        }
    }

    #[must_use]
    pub fn grants(self, permission: Permission) -> bool {
        self.permissions().contains(&permission)
    }
}
