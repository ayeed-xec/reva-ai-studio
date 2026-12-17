#![forbid(unsafe_code)]

mod analytics;
mod filter;
mod refresh;
mod report;
mod store;
mod summary;
mod weekly;

use std::sync::Arc;

use axum::Extension;
use axum::routing::get;
use studio_plugin::events::AccountDisabled;
use studio_plugin::{JobHandler, NavEntry, Permission, Plugin, PluginState, Routes, Subscription};
use studio_ports::class_records::{ClassRecords, NoClassRecords};
use studio_ports::inference::InferenceBackend;

pub const VIEW: Permission = Permission::new("insights.view");
pub const VIEW_PEOPLE: Permission = Permission::new("insights.view_people");
pub const WEEKLY_REPORT: Permission = Permission::new("insights.weekly_report");

pub const PERMISSIONS: &[Permission] = &[VIEW, VIEW_PEOPLE, WEEKLY_REPORT];

pub struct Insights {
    inference: Arc<dyn InferenceBackend>,
    records: Arc<dyn ClassRecords>,
}

impl Insights {
    pub fn new(inference: Arc<dyn InferenceBackend>) -> Self {
        Self {
            inference,
            records: Arc::new(NoClassRecords),
        }
    }

    #[must_use]
    pub fn with_class_records(mut self, records: Arc<dyn ClassRecords>) -> Self {
        self.records = records;
        self
    }
}

impl Plugin for Insights {
    fn id(&self) -> &'static str {
        "insights"
    }

    fn title(&self) -> &'static str {
        "Insights"
    }

    fn summary(&self) -> &'static str {
        "Shows management how the studio is used: active people, top users, each role's use, AI usage and a weekly AI-written summary."
    }

    fn permissions(&self) -> &'static [Permission] {
        PERMISSIONS
    }

    fn routes(&self) -> Routes {
        let records = Extension(Arc::clone(&self.records));
        Routes::new()
            .route("/filters", VIEW, get(report::filters))
            .route("/overview", VIEW, get(report::overview))
            .route("/top-users", VIEW, get(report::top_users))
            .route("/students", VIEW, get(report::students))
            .route("/faculty", VIEW, get(report::faculty))
            .route("/researchers", VIEW, get(report::researchers))
            .route("/ai", VIEW, get(report::ai))
            .route("/summaries", VIEW, get(report::summaries))
            .route(
                "/summary-mail",
                VIEW,
                get(report::summary_mail).put(report::set_summary_mail),
            )
            .route(
                "/weekly-report",
                WEEKLY_REPORT,
                get(weekly::download).layer(records.clone()),
            )
            .route(
                "/class-analytics",
                WEEKLY_REPORT,
                get(analytics::page).layer(records.clone()),
            )
            .route(
                "/weekly-report/options",
                WEEKLY_REPORT,
                get(weekly::options).layer(records),
            )
            .route(
                "/weekly-report/mail",
                WEEKLY_REPORT,
                axum::routing::put(weekly::set_mail),
            )
    }

    fn nav(&self) -> &'static [NavEntry] {
        &[
            NavEntry {
                section: "Insights",
                label: "Insights",
                path: "/insights",
                permission: VIEW,
            },
            NavEntry {
                section: "Insights",
                label: "Weekly report",
                path: "/reports/weekly",
                permission: WEEKLY_REPORT,
            },
            NavEntry {
                section: "Insights",
                label: "Class analytics",
                path: "/reports/analytics",
                permission: WEEKLY_REPORT,
            },
        ]
    }

    fn subscriptions(&self) -> Vec<Subscription> {
        vec![Subscription::new(
            "insights.stop_mailing_disabled_account",
            |disabled: AccountDisabled, state: PluginState| async move {
                weekly::forget(&state, disabled.user).await
            },
        )]
    }

    fn jobs(&self) -> Vec<JobHandler> {
        let mut handlers = refresh::handlers(&self.inference, &self.records);
        handlers.push(JobHandler::new(
            |job: ForgetDisabled, state: PluginState| async move {
                weekly::forget(&state, job.0.user).await
            },
        ));
        handlers
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
#[serde(transparent)]
pub(crate) struct ForgetDisabled(pub(crate) studio_plugin::events::DisabledAccountJob);

impl studio_plugin::Job for ForgetDisabled {
    const KIND: &'static str = studio_plugin::events::STOP_REPORT_MAIL_JOB;
    const MAX_ATTEMPTS: std::num::NonZeroU32 = std::num::NonZeroU32::MIN.saturating_add(19);
}
