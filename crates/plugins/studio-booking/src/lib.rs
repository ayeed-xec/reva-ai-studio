#![forbid(unsafe_code)]

mod boards;
pub mod clock;
mod deadline;
pub mod desk;
pub mod domain;
pub mod error;
pub mod grants;
mod http;
pub mod jobs;
pub mod lending;
pub mod reconcile;
pub mod service;
pub mod sessions;
pub mod settings;
mod settle;
mod store;

use std::sync::Arc;

use studio_plugin::{JobHandler, NavEntry, Permission, Plugin, Routes};

use crate::desk::Desk;

pub const BOOK_STUDENT_SLICE: Permission = Permission::new("booking.book_student_slice");
pub const BOOK_RESEARCHER_SLICE: Permission = Permission::new("booking.book_researcher_slice");
pub const MANAGE: Permission = Permission::new("booking.manage");

pub struct Booking {
    desk: Arc<Desk>,
}

impl Booking {
    pub fn new(desk: Desk) -> Self {
        Self {
            desk: Arc::new(desk),
        }
    }
}

impl Plugin for Booking {
    fn id(&self) -> &'static str {
        "booking"
    }

    fn permissions(&self) -> &'static [Permission] {
        &[BOOK_STUDENT_SLICE, BOOK_RESEARCHER_SLICE, MANAGE]
    }

    fn routes(&self) -> Routes {
        http::routes(&self.desk)
    }

    fn nav(&self) -> &'static [NavEntry] {
        &[
            NavEntry {
                section: "Compute",
                label: "Book GPU",
                path: "/booking",
                permission: BOOK_STUDENT_SLICE,
            },
            NavEntry {
                section: "Compute",
                label: "Research home",
                path: "/research",
                permission: BOOK_RESEARCHER_SLICE,
            },
            NavEntry {
                section: "Administration",
                label: "GPU allocation",
                path: "/admin/allocation",
                permission: MANAGE,
            },
        ]
    }

    fn jobs(&self) -> Vec<JobHandler> {
        jobs::handlers(&self.desk)
    }
}
