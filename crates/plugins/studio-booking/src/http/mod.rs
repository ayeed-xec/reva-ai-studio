mod admin;
mod cards;
mod holder;
mod views;

use std::sync::Arc;

use axum::Extension;
use axum::routing::{get, post, put};
use studio_plugin::{Permission, Routes};

use crate::desk::Desk;
use crate::domain::names::Pool;
use crate::{BOOK_CARD, BOOK_LAB_CARD, BOOK_RESEARCHER_SLICE, MANAGE, SEE_SIZES};

struct HolderPaths {
    board: &'static str,
    bookings: &'static str,
    standby: &'static str,
    action: &'static str,
}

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
        Pool::Researcher,
        BOOK_RESEARCHER_SLICE,
        &RESEARCHER,
    );
    let desk = Extension(Arc::clone(desk));
    routes
        .route(
            "/cards/menu",
            BOOK_CARD,
            get(cards::menu).layer(desk.clone()),
        )
        .route(
            "/cards/holds",
            BOOK_CARD,
            get(cards::mine).post(cards::book).layer(desk.clone()),
        )
        .route(
            "/cards/labs",
            BOOK_LAB_CARD,
            post(cards::book_lab).layer(desk.clone()),
        )
        .route("/cards/holds/{id}/release", BOOK_CARD, post(cards::release))
        .route("/cards", MANAGE, get(cards::states).layer(desk.clone()))
        .route("/sizes", SEE_SIZES, get(admin::sizes))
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
