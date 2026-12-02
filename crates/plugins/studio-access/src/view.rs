use serde::Serialize;
use studio_auth::roles::{Assignment, Role, RoleChange};
use studio_auth::user::UserId;
use time::OffsetDateTime;

#[derive(Serialize)]
pub(crate) struct RoleList {
    pub(crate) roles: Vec<Role>,
}

#[derive(Serialize)]
pub(crate) struct CataloguePermission {
    pub(crate) key: &'static str,
    pub(crate) scopable: bool,
}

#[derive(Serialize)]
pub(crate) struct CatalogueView {
    pub(crate) permissions: Vec<CataloguePermission>,
}

#[derive(Serialize)]
pub(crate) struct PersonRoles {
    pub(crate) id: UserId,
    pub(crate) display_name: String,
    pub(crate) assignments: Vec<Assignment>,
}

#[derive(Serialize)]
pub(crate) struct PeopleRoles {
    pub(crate) people: Vec<PersonRoles>,
}

#[derive(Serialize)]
pub(crate) struct HistoryPage {
    pub(crate) changes: Vec<RoleChange>,
    #[serde(with = "time::serde::rfc3339::option")]
    pub(crate) next_before: Option<OffsetDateTime>,
}
