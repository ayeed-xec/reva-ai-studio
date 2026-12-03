#![forbid(unsafe_code)]

mod http;

use std::sync::Arc;

use axum::Extension;
use axum::routing::{get, post};
use studio_plugin::{NavEntry, Permission, Plugin, Routes};
use studio_ports::inference::InferenceBackend;

pub const USE: Permission = Permission::new("chat.use");

pub struct Chat {
    inference: Arc<dyn InferenceBackend>,
}

impl Chat {
    pub fn new(inference: Arc<dyn InferenceBackend>) -> Self {
        Self { inference }
    }
}

impl Plugin for Chat {
    fn id(&self) -> &'static str {
        "chat"
    }

    fn title(&self) -> &'static str {
        "Chat"
    }

    fn summary(&self) -> &'static str {
        "Students and staff chat with the class model."
    }

    fn permissions(&self) -> &'static [Permission] {
        &[USE]
    }

    fn routes(&self) -> Routes {
        let inference = Extension(Arc::clone(&self.inference));
        Routes::new()
            .route("/models", USE, get(http::models).layer(inference.clone()))
            .route("/completions", USE, post(http::complete).layer(inference))
    }

    fn nav(&self) -> &'static [NavEntry] {
        &[
            NavEntry {
                section: "AI",
                label: "Chat",
                path: "/chat",
                permission: USE,
            },
            NavEntry {
                section: "AI",
                label: "Models",
                path: "/models",
                permission: USE,
            },
        ]
    }
}
