mod admin;
mod holder;
mod views;

use std::sync::Arc;

use axum::Extension;
use axum::routing::{get, post, put};
use studio_plugin::{Permission, Routes};

use crate::desk::Desk;
use crate::domain::names::Pool;
use crate::{BOOK_RESEARCHER_SLICE, BOOK_STUDENT_SLICE, MANAGE};

struct HolderPaths {
    board: &'static str,
    bookings: &'static str,
    standby: &'static str,
    action: &'static str,
}

const STUDENT: HolderPaths = HolderPaths {
    board: "/student/board",
    bookings: "/student/bookings",
    standby: "/student/standby",
    action: "/student/bookings/{id}/{action}",
};

const RESEARCHER: HolderPaths = HolderPaths {
    board: "/researcher/board",
    bookings: "/researcher/bookings",
    standby: "/researcher/standby",
    action: "/researcher/bookings/{id}/{action}",
};

pub fn routes(desk: &Arc<Desk>) -> Routes {
    let routes = holder_routes(
        Routes::new(),
        desk,
        Pool::Student,
        BOOK_STUDENT_SLICE,
        &STUDENT,
    );
    let routes = holder_routes(
        routes,
        desk,
        Pool::Researcher,
        BOOK_RESEARCHER_SLICE,
        &RESEARCHER,
    );
    let desk = Extension(Arc::clone(desk));
    routes
        .route(
            "/allocation",
            MANAGE,
            get(admin::allocation).layer(desk.clone()),
        )
        .route(
            "/allocation/lending/{lender}",
            MANAGE,
            put(admin::set_lending),
        )
        .route(
            "/allocation/bookings/{id}/release",
            MANAGE,
            post(admin::release).layer(desk),
        )
        .route(
            "/allocation/time-rules",
            MANAGE,
            post(admin::queue_time_rules),
        )
        .route(
            "/allocation/reconcile",
            MANAGE,
            post(admin::queue_reconcile),
        )
}

fn holder_routes(
    routes: Routes,
    desk: &Arc<Desk>,
    pool: Pool,
    permission: Permission,
    paths: &HolderPaths,
) -> Routes {
    let counter = Extension(holder::Counter {
        desk: Arc::clone(desk),
        pool,
    });
    routes
        .route(
            paths.board,
            permission,
            get(holder::board).layer(counter.clone()),
        )
        .route(
            paths.bookings,
            permission,
            post(holder::book).layer(counter.clone()),
        )
        .route(
            paths.standby,
            permission,
            post(holder::join_standby).layer(counter.clone()),
        )
        .route(paths.action, permission, post(holder::act).layer(counter))
}
