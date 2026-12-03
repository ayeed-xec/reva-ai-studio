#![forbid(unsafe_code)]

mod class_lists;
mod cohort;
mod error;
mod http;
mod person;
mod plan;
mod roster;
mod service;
mod store;
mod teachers;

use axum::routing::{get, post, put};
use studio_plugin::{NavEntry, Permission, Plugin, Routes};

use crate::http::{cohorts, teaching};

pub use crate::class_lists::ClassLists;

pub const LIST_USERS: Permission = Permission::new("people.list_users");
pub const MANAGE_COHORTS: Permission = Permission::new("people.manage_cohorts");
pub const VIEW_OWN_COHORTS: Permission = Permission::new("people.view_own_cohorts");
pub const VIEW_ROSTER: Permission = Permission::new("people.view_roster");
pub const IMPORT_ROSTER: Permission = Permission::new("people.import_roster");
pub const LIST_FACULTY: Permission = Permission::new("people.list_faculty");

pub struct People;

impl Plugin for People {
    fn id(&self) -> &'static str {
        "people"
    }

    fn permissions(&self) -> &'static [Permission] {
        &[
            LIST_USERS,
            MANAGE_COHORTS,
            VIEW_OWN_COHORTS,
            VIEW_ROSTER,
            IMPORT_ROSTER,
            LIST_FACULTY,
        ]
    }

    fn scoped_permissions(&self) -> &'static [Permission] {
        &[VIEW_OWN_COHORTS, VIEW_ROSTER, IMPORT_ROSTER, LIST_FACULTY]
    }

    fn routes(&self) -> Routes {
        Routes::new()
            .route("/users", LIST_USERS, get(http::users))
            .route("/faculty", LIST_FACULTY, get(cohorts::faculty))
            .route(
                "/cohorts",
                MANAGE_COHORTS,
                get(cohorts::list).post(cohorts::create),
            )
            .route("/cohorts/{cohort}", MANAGE_COHORTS, get(cohorts::roster))
            .route(
                "/cohorts/{cohort}/roster/preview",
                MANAGE_COHORTS,
                post(cohorts::preview),
            )
            .route(
                "/cohorts/{cohort}/roster",
                MANAGE_COHORTS,
                post(cohorts::import),
            )
            .route(
                "/cohorts/{cohort}/faculty/{faculty}",
                MANAGE_COHORTS,
                put(cohorts::assign).delete(cohorts::unassign),
            )
            .route(
                "/teaching/cohorts",
                VIEW_OWN_COHORTS,
                get(teaching::cohorts),
            )
            .route(
                "/teaching/cohorts/{cohort}",
                VIEW_OWN_COHORTS,
                get(cohorts::roster),
            )
            .route(
                "/teaching/cohorts/{cohort}/roster/preview",
                VIEW_OWN_COHORTS,
                post(cohorts::preview),
            )
            .route(
                "/teaching/cohorts/{cohort}/roster",
                VIEW_OWN_COHORTS,
                post(cohorts::import),
            )
    }

    fn nav(&self) -> &'static [NavEntry] {
        &[
            NavEntry {
                section: "Administration",
                label: "Users",
                path: "/admin/users",
                permission: LIST_USERS,
            },
            NavEntry {
                section: "Administration",
                label: "Batches",
                path: "/admin/batches",
                permission: MANAGE_COHORTS,
            },
            NavEntry {
                section: "Teaching",
                label: "My batches",
                path: "/batches",
                permission: VIEW_OWN_COHORTS,
            },
        ]
    }
}
