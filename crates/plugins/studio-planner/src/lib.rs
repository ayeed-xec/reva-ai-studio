#![forbid(unsafe_code)]

pub mod attendance_jobs;
pub mod capacity;
pub mod contract;
pub mod directory;
pub mod error;
pub mod gpus;
mod http;
pub mod lab_plan;
pub mod live;
mod live_http;
pub mod plan;
pub mod seat_jobs;
pub mod seats;
pub mod store;
pub use store as service;
pub mod settings;

use std::sync::Arc;

use axum::Extension;
use axum::routing::{get, post, put};
use studio_plugin::{JobHandler, NavEntry, Permission, Plugin, Routes};

use crate::directory::Directory;

pub const VIEW: Permission = Permission::new("planner.view");
pub const BOOK: Permission = Permission::new("planner.book");
pub const REQUEST: Permission = Permission::new("planner.request");
pub const MANAGE: Permission = Permission::new("planner.manage");

pub const PERMISSIONS: &[Permission] = &[VIEW, BOOK, REQUEST, MANAGE];

pub struct Planner {
    directory: Arc<dyn Directory>,
    cluster: gpus::cluster::ClusterSource,
}

impl Planner {
    pub fn new(directory: Arc<dyn Directory>) -> Self {
        Self {
            directory,
            cluster: gpus::cluster::ClusterSource::in_cluster(),
        }
    }

    fn wired(&self) -> http::Wired {
        Extension(Arc::new(http::Wiring {
            directory: Arc::clone(&self.directory),
            cluster: self.cluster.clone(),
        }))
    }

    #[must_use]
    pub fn importing_from(mut self, cluster: gpus::cluster::ClusterSource) -> Self {
        self.cluster = cluster;
        self
    }
}

fn attendance_routes(routes: Routes, wired: &http::Wired) -> Routes {
    routes
        .route(
            "/reservations/{id}/attendance",
            BOOK,
            get(live_http::attendance)
                .put(live_http::save_attendance)
                .layer(wired.clone()),
        )
        .route(
            "/reservations/{id}/attendance/rows",
            BOOK,
            post(live_http::mark_rows).layer(wired.clone()),
        )
}

fn gpu_routes(routes: Routes, wired: &http::Wired) -> Routes {
    routes
        .route(
            "/gpus/import",
            MANAGE,
            get(http::preview_import)
                .post(http::apply_import)
                .layer(wired.clone()),
        )
        .route(
            "/gpus",
            MANAGE,
            get(http::list_gpus)
                .post(http::add_gpu)
                .layer(wired.clone()),
        )
        .route(
            "/gpus/{id}",
            MANAGE,
            put(http::edit_gpu).layer(wired.clone()),
        )
        .route(
            "/gpus/{id}/shares",
            MANAGE,
            post(http::regenerate_shares).layer(wired.clone()),
        )
        .route(
            "/shares/{id}",
            MANAGE,
            put(http::change_share).layer(wired.clone()),
        )
}

impl Plugin for Planner {
    fn id(&self) -> &'static str {
        "planner"
    }

    fn title(&self) -> &'static str {
        "Calendar and planner"
    }

    fn summary(&self) -> &'static str {
        "One GPU calendar for labs, practice, personal use and blocked time."
    }

    fn permissions(&self) -> &'static [Permission] {
        PERMISSIONS
    }

    fn routes(&self) -> Routes {
        let wired = self.wired();
        attendance_routes(gpu_routes(Routes::new(), &wired), &wired)
            .route("/preview", BOOK, post(http::preview).layer(wired.clone()))
            .route("/labs", BOOK, post(http::labs).layer(wired.clone()))
            .route(
                "/requests",
                REQUEST,
                post(http::requests).layer(wired.clone()),
            )
            .route("/blocks", MANAGE, post(http::blocks).layer(wired.clone()))
            .route("/calendar", VIEW, get(http::calendar).layer(wired.clone()))
            .route(
                "/reservations/{id}/turns",
                VIEW,
                get(http::turns).layer(wired.clone()),
            )
            .route(
                "/reservations/{id}/plan",
                BOOK,
                get(http::get_plan).put(http::put_plan).layer(wired.clone()),
            )
            .route(
                "/reservations/{id}/plan/preview",
                BOOK,
                post(http::preview_plan).layer(wired.clone()),
            )
            .route(
                "/reservations/{id}/decide",
                MANAGE,
                post(http::decide).layer(wired.clone()),
            )
            .route(
                "/reservations/{id}/cancel",
                VIEW,
                post(http::cancel).layer(wired.clone()),
            )
            .route(
                "/settings",
                MANAGE,
                get(http::get_settings)
                    .put(http::put_settings)
                    .layer(wired.clone()),
            )
            .route(
                "/approval-rules",
                MANAGE,
                get(http::get_rules)
                    .put(http::put_rules)
                    .layer(wired.clone()),
            )
            .route("/live", BOOK, get(live_http::classes).layer(wired.clone()))
            .route(
                "/reservations/{id}/live",
                BOOK,
                get(live_http::live).layer(wired.clone()),
            )
            .route(
                "/reservations/{id}/live/messages",
                BOOK,
                post(live_http::message).layer(wired.clone()),
            )
            .route(
                "/reservations/{id}/live/swap",
                BOOK,
                post(live_http::swap).layer(wired.clone()),
            )
            .route(
                "/reservations/{id}/live/extend",
                BOOK,
                post(live_http::extend).layer(wired.clone()),
            )
            .route(
                "/reservations/{id}/live/spare",
                BOOK,
                post(live_http::spare).layer(wired.clone()),
            )
            .route(
                "/messages",
                VIEW,
                get(live_http::my_messages).layer(wired.clone()),
            )
            .route(
                "/me/next-turn",
                VIEW,
                get(live_http::next_turn).layer(wired.clone()),
            )
            .route(
                "/practice",
                REQUEST,
                get(live_http::practice).layer(wired.clone()),
            )
    }

    fn jobs(&self) -> Vec<JobHandler> {
        vec![
            seat_jobs::handler(Arc::clone(&self.directory)),
            attendance_jobs::handler(Arc::clone(&self.directory)),
        ]
    }

    fn nav(&self) -> &'static [NavEntry] {
        &[
            NavEntry {
                section: "Teaching",
                label: "Timetable and booking",
                path: "/planner/booking",
                permission: BOOK,
            },
            NavEntry {
                section: "Teaching",
                label: "Live class",
                path: "/planner/live",
                permission: BOOK,
            },
            NavEntry {
                section: "Administration",
                label: "GPU calendar",
                path: "/planner/calendar",
                permission: MANAGE,
            },
            NavEntry {
                section: "Administration",
                label: "GPU and planning",
                path: "/admin/settings/gpu",
                permission: MANAGE,
            },
            NavEntry {
                section: "Learn",
                label: "Practice requests",
                path: "/planner/practice",
                permission: REQUEST,
            },
        ]
    }
}
