#![forbid(unsafe_code)]

mod batch_requests;
mod class_lists;
mod cohort;
mod error;
mod grants;
mod http;
mod person;
mod plan;
mod request_service;
mod requests;
mod roster;
mod service;
mod staff;
mod store;
mod teachers;

use axum::routing::{delete, get, post, put};
use studio_plugin::{NavEntry, Permission, Plugin, Routes};

use crate::http::{batch, cohorts, compute, teaching};

pub use crate::class_lists::ClassLists;
pub use crate::grants::GrantLedger;

pub const LIST_USERS: Permission = Permission::new("people.list_users");
pub const MANAGE_COHORTS: Permission = Permission::new("people.manage_cohorts");
pub const VIEW_OWN_COHORTS: Permission = Permission::new("people.view_own_cohorts");
pub const VIEW_ROSTER: Permission = Permission::new("people.view_roster");
pub const IMPORT_ROSTER: Permission = Permission::new("people.import_roster");
pub const LIST_FACULTY: Permission = Permission::new("people.list_faculty");
pub const REQUEST_COMPUTE: Permission = Permission::new("people.request_compute");
pub const REQUEST_BATCH: Permission = Permission::new("people.request_batch");
pub const ENDORSE_REQUEST: Permission = Permission::new("people.endorse_request");
pub const APPROVE_REQUEST: Permission = Permission::new("people.approve_request");
pub const TEACH: Permission = Permission::new("people.teach");

pub const PERMISSIONS: &[Permission] = &[
    LIST_USERS,
    MANAGE_COHORTS,
    VIEW_OWN_COHORTS,
    VIEW_ROSTER,
    IMPORT_ROSTER,
    LIST_FACULTY,
    REQUEST_COMPUTE,
    REQUEST_BATCH,
    ENDORSE_REQUEST,
    APPROVE_REQUEST,
    TEACH,
];

#[derive(Clone, Copy, Debug, Default)]
pub struct People {
    cluster_access: bool,
}

impl People {
    pub const fn new() -> Self {
        Self {
            cluster_access: false,
        }
    }

    pub const fn with_cluster_access() -> Self {
        Self {
            cluster_access: true,
        }
    }
}

impl Plugin for People {
    fn id(&self) -> &'static str {
        "people"
    }

    fn title(&self) -> &'static str {
        "People"
    }

    fn summary(&self) -> &'static str {
        "Accounts, batches, rosters and requests for GPU hours."
    }

    fn permissions(&self) -> &'static [Permission] {
        PERMISSIONS
    }

    fn scoped_permissions(&self) -> &'static [Permission] {
        &[VIEW_OWN_COHORTS, VIEW_ROSTER, IMPORT_ROSTER, LIST_FACULTY]
    }

    fn routes(&self) -> Routes {
        let routes = Routes::new()
            .route("/users", LIST_USERS, get(http::users))
            .route("/users", Permission::ROLES_MANAGE, post(http::add));
        let routes = if self.cluster_access {
            routes
        } else {
            routes.route(
                "/users/{user}/disabled",
                Permission::ROLES_MANAGE,
                put(http::set_disabled),
            )
        };
        batch_routes(routes)
            .route(
                "/me/staff-details",
                VIEW_OWN_COHORTS,
                get(staff::mine).put(staff::save_mine),
            )
            .route(
                "/users/{user}/staff-details",
                Permission::ROLES_MANAGE,
                get(staff::of_person).put(staff::save_for_person),
            )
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
            .route("/grants/mine", REQUEST_COMPUTE, get(compute::mine))
            .route("/grants/requests", REQUEST_COMPUTE, post(compute::submit))
            .route(
                "/grants/endorsements",
                ENDORSE_REQUEST,
                get(compute::endorsements),
            )
            .route(
                "/grants/requests/{request}/endorse",
                ENDORSE_REQUEST,
                post(compute::endorse),
            )
            .route(
                "/grants/approvals",
                APPROVE_REQUEST,
                get(compute::approvals),
            )
            .route(
                "/grants/requests/{request}/approve",
                APPROVE_REQUEST,
                post(compute::approve),
            )
            .route(
                "/grants/requests/{request}/decline",
                APPROVE_REQUEST,
                post(compute::decline),
            )
    }

    fn nav(&self) -> &'static [NavEntry] {
        &[
            NavEntry {
                section: "Administration",
                label: "People",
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
            NavEntry {
                section: "Administration",
                label: "Requests",
                path: "/admin/requests",
                permission: APPROVE_REQUEST,
            },
        ]
    }
}

fn batch_routes(routes: Routes) -> Routes {
    routes
        .route(
            "/cohorts/{cohort}/students/{roll_number}",
            MANAGE_COHORTS,
            delete(cohorts::remove_student),
        )
        .route(
            "/teaching/cohorts/{cohort}/students/{roll_number}",
            VIEW_OWN_COHORTS,
            delete(cohorts::remove_student),
        )
        .route("/batch-requests/mine", VIEW_OWN_COHORTS, get(batch::mine))
        .route(
            "/me/batch",
            REQUEST_BATCH,
            get(batch::my_batch).post(batch::ask_to_join),
        )
        .route("/batch-requests", VIEW_OWN_COHORTS, post(batch::submit))
        .route("/batch-requests/open", MANAGE_COHORTS, get(batch::open))
        .route(
            "/batch-requests/{request}/decide",
            MANAGE_COHORTS,
            post(batch::decide),
        )
}
