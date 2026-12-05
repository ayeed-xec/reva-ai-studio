#![forbid(unsafe_code)]

pub mod aidaptiv;
mod boards;
mod capacity;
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

use studio_plugin::{
    JobHandler, NavEntry, Permission, Persona, Plugin, PluginState, Policy, PolicyField, Routes,
    WorkCheck,
};

use crate::desk::Desk;

pub const BOOK_RESEARCHER_SLICE: Permission = Permission::new("booking.book_researcher_slice");
pub const MANAGE: Permission = Permission::new("booking.manage");
pub const QUEUE_JOB: Permission = Permission::new("booking.queue_job");
pub const SEE_SIZES: Permission = Permission::new("booking.see_sizes");

pub const STUDENTS_SEE: PolicyField = PolicyField::flag(
    "booking.students_see",
    "Students see GPU booking",
    "When this is off, people whose only role is Student never see GPU booking, even if a role would let them book.",
    true,
);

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

    fn title(&self) -> &'static str {
        "GPU booking"
    }

    fn summary(&self) -> &'static str {
        "Researchers book GPU time slots and run their sessions in them."
    }

    fn permissions(&self) -> &'static [Permission] {
        &[BOOK_RESEARCHER_SLICE, MANAGE, QUEUE_JOB, SEE_SIZES]
    }

    fn routes(&self) -> Routes {
        http::routes(&self.desk)
    }

    fn nav(&self) -> &'static [NavEntry] {
        &[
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

    fn policies(&self) -> &'static [PolicyField] {
        &[STUDENTS_SEE, aidaptiv::SWITCH]
    }

    fn withheld(&self, policy: &Policy, persona: Persona) -> Vec<Permission> {
        if persona == Persona::Student && !policy.flag(&STUDENTS_SEE) {
            vec![BOOK_RESEARCHER_SLICE]
        } else {
            Vec::new()
        }
    }

    fn running_work(&self, state: PluginState) -> WorkCheck {
        Box::pin(async move {
            service::live_bookings(state.db.pool())
                .await
                .map_err(|error| error.to_string())
        })
    }
}
