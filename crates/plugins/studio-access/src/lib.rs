#![forbid(unsafe_code)]

mod error;
mod http;
mod view;

use axum::routing::{delete, get, post, put};
use studio_plugin::{NavEntry, Permission, Plugin, Routes};

pub struct Access;

impl Plugin for Access {
    fn id(&self) -> &'static str {
        "access"
    }

    fn title(&self) -> &'static str {
        "Role permissions"
    }

    fn summary(&self) -> &'static str {
        "Decides what each role may do in the studio."
    }

    fn permissions(&self) -> &'static [Permission] {
        &[]
    }

    fn routes(&self) -> Routes {
        let view = Permission::ROLES_VIEW;
        let manage = Permission::ROLES_MANAGE;
        Routes::new()
            .route("/roles", view, get(http::roles))
            .route("/roles", manage, post(http::create_role))
            .route("/roles/{role}", manage, put(http::edit_role))
            .route("/roles/{role}", manage, delete(http::delete_role))
            .route("/catalogue", view, get(http::catalogue))
            .route("/assignments", view, get(http::assignments))
            .route("/assignments", manage, post(http::assign))
            .route("/assignments/{assignment}", manage, delete(http::unassign))
            .route("/history", view, get(http::history))
    }

    fn nav(&self) -> &'static [NavEntry] {
        &[NavEntry {
            section: "Advanced",
            label: "Role permissions",
            path: "/admin/access",
            permission: Permission::ROLES_VIEW,
        }]
    }
}
