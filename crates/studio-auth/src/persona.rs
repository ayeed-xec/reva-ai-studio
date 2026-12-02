use serde::{Deserialize, Serialize};

use crate::permission::MONITORING_ACKNOWLEDGE;
use crate::permission::{
    BOOKING_BOOK_RESEARCHER_SLICE, BOOKING_BOOK_STUDENT_SLICE, BOOKING_MANAGE, BOOKING_QUEUE_JOB,
    CHAT_USE, FINETUNE_RUN, GATEWAY_CONFIGURE, GATEWAY_USE, GRADING_REVIEW, GRADING_SUBMIT,
    LABS_AUTHOR, LABS_OPEN, LABS_PUBLISH, MONITORING_VIEW, PEOPLE_APPROVE_REQUEST,
    PEOPLE_ENDORSE_REQUEST, PEOPLE_LIST_USERS, PEOPLE_MANAGE_COHORTS, PEOPLE_REQUEST_COMPUTE,
    PEOPLE_VIEW_OWN_COHORTS, Permission, RELEASES_VIEW, SHELL_NAVIGATE,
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
    GRADING_SUBMIT,
    GATEWAY_USE,
    BOOKING_BOOK_STUDENT_SLICE,
    PEOPLE_REQUEST_COMPUTE,
    SHELL_NAVIGATE,
    CHAT_USE,
    RELEASES_VIEW,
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
];

const RESEARCHER: &[Permission] = &[
    BOOKING_BOOK_RESEARCHER_SLICE,
    BOOKING_QUEUE_JOB,
    FINETUNE_RUN,
    SHELL_NAVIGATE,
];

const ADMIN: &[Permission] = &[
    BOOKING_MANAGE,
    PEOPLE_APPROVE_REQUEST,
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
