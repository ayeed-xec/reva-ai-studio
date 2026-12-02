#![forbid(unsafe_code)]

mod http;

use axum::routing::get;
use studio_plugin::{NavEntry, Permission, Plugin, Routes};

pub const LIST_USERS: Permission = Permission::new("people.list_users");

pub struct People;

impl Plugin for People {
    fn id(&self) -> &'static str {
        "people"
    }

    fn permissions(&self) -> &'static [Permission] {
        &[LIST_USERS]
    }

    fn routes(&self) -> Routes {
        Routes::new().route("/users", LIST_USERS, get(http::users))
    }

    fn nav(&self) -> &'static [NavEntry] {
        &[NavEntry {
            section: "Administration",
            label: "Users",
            path: "/admin/users",
            permission: LIST_USERS,
        }]
    }
}
