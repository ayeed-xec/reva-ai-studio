use axum::http::StatusCode;
use studio_plugin::Problem;

#[derive(Debug, thiserror::Error)]
pub enum RoleError {
    #[error("Give the role a name.")]
    BlankName,
    #[error("Keep the role name to 60 characters or fewer.")]
    NameTooLong(String),
    #[error("Start the role name with a letter, for example \"Lab assistant\".")]
    UnusableName(String),
    #[error("A role called {0} already exists. Choose another name.")]
    NameTaken(String),
    #[error("{0} is built in, so its name cannot change.")]
    BuiltinRenamed(String),
    #[error("{0} is built in and cannot be deleted.")]
    BuiltinDeleted(String),
    #[error("{holders} people hold {name}. Move them to another role before deleting it.")]
    InUse { name: String, holders: i64 },
    #[error(
        "The Admin role always keeps the right to manage roles, so someone can always fix access."
    )]
    AdminKeepsRolesManage,
    #[error(
        "One of the chosen permissions is not part of this studio. Reload the page and choose again."
    )]
    UnknownPermission(String),
    #[error(
        "A role for one batch or lab can only hold permissions that are checked per batch or lab. Remove the others or make the role apply to the whole studio."
    )]
    NotScopable(String),
    #[error("{0} applies to the whole studio, so it cannot be given for one batch or lab.")]
    GlobalOnly(String),
    #[error("{0} applies to one batch. Choose the batch.")]
    BatchOnly(String),
    #[error("{0} applies to one lab. Choose the lab.")]
    LabOnly(String),
    #[error("Choose an end date in the future, or leave it empty.")]
    EndInPast,
    #[error("That role no longer exists. Reload the page.")]
    RoleNotFound,
    #[error("That person no longer holds this role there. Reload the page.")]
    AssignmentNotFound,
    #[error(
        "That person is not on the list of people. Add them on People first, then give them a role."
    )]
    PersonNotFound,
    #[error("Write the person's full name, in up to 100 characters.")]
    PersonNameMissing,
    #[error("Write the email address the person signs in with, such as name@reva.edu.in.")]
    EmailMissing,
    #[error("{0} is already on the list of people. Change their role there instead.")]
    EmailTaken(String),
    #[error("This person already holds {0} there.")]
    AlreadyHolds(String),
    #[error("{0} comes from REVA sign-in. Change it in REVA's directory.")]
    DirectoryManaged(String),
    #[error(
        "{0} is not one of the four built-in roles. Choose Student, Faculty, Researcher or Admin."
    )]
    NotBuiltinRole(String),
    #[error("Only people who manage roles can change them. Ask the AI Lab administrators.")]
    NotAllowed,
    #[error(
        "You can only give access you hold yourself. Ask the AI Lab administrators to make this change."
    )]
    Escalation,
    #[error(
        "You are the last person who can manage roles. Give the Admin role to someone else first."
    )]
    LastAdmin,
    #[error("the database could not complete the roles request: {0}")]
    Database(#[from] sqlx::Error),
}

impl RoleError {
    fn answer(&self) -> (StatusCode, &'static str) {
        match self {
            Self::BlankName => (StatusCode::UNPROCESSABLE_ENTITY, "blank_role_name"),
            Self::NameTooLong(_) => (StatusCode::UNPROCESSABLE_ENTITY, "role_name_too_long"),
            Self::UnusableName(_) => (StatusCode::UNPROCESSABLE_ENTITY, "unusable_role_name"),
            Self::NameTaken(_) => (StatusCode::CONFLICT, "role_name_taken"),
            Self::BuiltinRenamed(_) => (StatusCode::CONFLICT, "builtin_role_renamed"),
            Self::BuiltinDeleted(_) => (StatusCode::CONFLICT, "builtin_role_deleted"),
            Self::InUse { .. } => (StatusCode::CONFLICT, "role_in_use"),
            Self::AdminKeepsRolesManage => (StatusCode::CONFLICT, "admin_keeps_roles_manage"),
            Self::UnknownPermission(_) => (StatusCode::UNPROCESSABLE_ENTITY, "unknown_permission"),
            Self::NotScopable(_) => (StatusCode::UNPROCESSABLE_ENTITY, "permission_not_scopable"),
            Self::GlobalOnly(_) | Self::BatchOnly(_) | Self::LabOnly(_) => {
                (StatusCode::UNPROCESSABLE_ENTITY, "role_scope_mismatch")
            }
            Self::EndInPast => (StatusCode::UNPROCESSABLE_ENTITY, "end_in_past"),
            Self::RoleNotFound => (StatusCode::NOT_FOUND, "role_not_found"),
            Self::AssignmentNotFound => (StatusCode::NOT_FOUND, "assignment_not_found"),
            Self::PersonNotFound => (StatusCode::NOT_FOUND, "person_not_found"),
            Self::PersonNameMissing => (StatusCode::UNPROCESSABLE_ENTITY, "person_name_missing"),
            Self::EmailMissing => (StatusCode::UNPROCESSABLE_ENTITY, "email_missing"),
            Self::EmailTaken(_) => (StatusCode::CONFLICT, "email_taken"),
            Self::AlreadyHolds(_) => (StatusCode::CONFLICT, "already_holds_role"),
            Self::DirectoryManaged(_) => (StatusCode::CONFLICT, "directory_role"),
            Self::NotBuiltinRole(_) => (StatusCode::UNPROCESSABLE_ENTITY, "not_builtin_role"),
            Self::NotAllowed => (StatusCode::FORBIDDEN, "roles_manage_required"),
            Self::Escalation => (StatusCode::FORBIDDEN, "permission_not_held"),
            Self::LastAdmin => (StatusCode::CONFLICT, "last_admin"),
            Self::Database(_) => (StatusCode::SERVICE_UNAVAILABLE, "roles_unavailable"),
        }
    }
}

impl From<RoleError> for Problem {
    fn from(error: RoleError) -> Self {
        let (status, code) = error.answer();
        if status.is_server_error() {
            tracing::error!(%error, "a roles request failed");
            return Self::new(
                status,
                code,
                "Roles could not be read or saved right now. Try again in a minute.",
            );
        }
        Self::new(status, code, error.to_string())
    }
}
