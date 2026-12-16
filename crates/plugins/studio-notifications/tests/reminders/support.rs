use std::error::Error;
use std::sync::Arc;
use std::time::Duration;

use studio_db::TestDb;
use studio_notifications::Notifications;
use studio_observability::Metrics;
use studio_plugin::events::teaching::{GradesReleased, LabPublished};
use studio_plugin::{Clock, EventBus, ManualClock, PluginState, UserId};
use studio_ports::fakes::{CollectingNotifier, InMemoryRoster, InMemorySubmissions};
use studio_ports::notifier::Notification;
use studio_ports::roster::{BatchId, PersonId, RosterEntry};
use studio_server::registry::Registry;
use studio_server::runner::JobRunner;
use time::{Duration as Span, OffsetDateTime};
use uuid::Uuid;

pub type TestResult = Result<(), Box<dyn Error>>;

const MONDAY_NINE_AM: i64 = 1_796_115_600;

pub struct Studio {
    pub state: PluginState,
    pub clock: Arc<ManualClock>,
    pub notifier: Arc<CollectingNotifier>,
    pub roster: Arc<InMemoryRoster>,
    pub submissions: Arc<InMemorySubmissions>,
    pub batch: Uuid,
    jobs: JobRunner,
    database: TestDb,
}

pub async fn studio() -> Result<Studio, Box<dyn Error>> {
    let database = TestDb::new().await?;
    let notifier = Arc::new(CollectingNotifier::new());
    let roster = Arc::new(InMemoryRoster::new());
    let submissions = Arc::new(InMemorySubmissions::new());
    let registry = Registry::new(vec![Box::new(Notifications::new(
        notifier.clone(),
        Vec::new(),
        roster.clone(),
        submissions.clone(),
    ))])?;
    let clock = Arc::new(ManualClock::starting_at(
        OffsetDateTime::from_unix_timestamp(MONDAY_NINE_AM)?,
    ));
    let shared_clock: Arc<dyn Clock> = clock.clone();
    let state = PluginState::new(
        database.db().clone(),
        EventBus::new(registry.subscriptions()),
        shared_clock,
    );
    let jobs = JobRunner::new(state.clone(), Arc::new(Metrics::new()?), registry.jobs());
    Ok(Studio {
        state,
        clock,
        notifier,
        roster,
        submissions,
        batch: Uuid::now_v7(),
        jobs,
        database,
    })
}

impl Studio {
    pub async fn student(
        &self,
        batch: Uuid,
        roll: &str,
        name: &str,
        with_account: bool,
    ) -> Result<Option<PersonId>, Box<dyn Error>> {
        let email = format!("{roll}@example.org");
        let person = if with_account {
            let id = Uuid::now_v7();
            sqlx::query("INSERT INTO users (id, display_name, email) VALUES ($1, $2, $3)")
                .bind(id)
                .bind(name)
                .bind(&email)
                .execute(self.database.db().pool())
                .await?;
            Some(PersonId::from_uuid(id))
        } else {
            None
        };
        self.roster.enrol(
            BatchId::from_uuid(batch),
            RosterEntry {
                roll_number: roll.to_owned(),
                display_name: name.to_owned(),
                email,
                person,
            },
        );
        Ok(person)
    }

    pub fn publish_lab(&self, batch: Uuid, due_in: Span) -> Uuid {
        let assignment = Uuid::now_v7();
        self.publish_lab_again(assignment, batch, due_in);
        assignment
    }

    pub fn publish_lab_again(&self, assignment: Uuid, batch: Uuid, due_in: Span) {
        let now = self.clock.now();
        self.state.publish(&LabPublished {
            assignment,
            lab: Uuid::now_v7(),
            batch,
            version: 1,
            title: "Intro to NumPy".to_owned(),
            checks_key: "labs/intro/v1/checks.py".to_owned(),
            opens_at: now,
            due_at: now + due_in,
            published_by: UserId::from_uuid(Uuid::nil()),
        });
    }

    pub fn release_grades(&self, assignment: Uuid, batch: Uuid) {
        self.state.publish(&GradesReleased {
            assignment,
            batch,
            released_by: UserId::from_uuid(Uuid::nil()),
        });
    }

    pub async fn inbox(&self, user: Uuid) -> Result<Vec<String>, Box<dyn Error>> {
        Ok(sqlx::query_scalar(
            "SELECT subject FROM notifications_inbox WHERE user_id = $1 ORDER BY created_at",
        )
        .bind(user)
        .fetch_all(self.database.db().pool())
        .await?)
    }

    pub async fn topics_sent(&self) -> Result<Vec<String>, Box<dyn Error>> {
        Ok(sqlx::query_scalar(
            "SELECT DISTINCT topic FROM notifications_deliveries WHERE state = 'delivered' ORDER BY topic",
        )
        .fetch_all(self.database.db().pool())
        .await?)
    }

    pub async fn settle(&self) -> Result<Vec<Notification>, Box<dyn Error>> {
        let mut idle = 0;
        while idle < 4 {
            if self.jobs.tick().await?.is_some() {
                idle = 0;
            } else {
                idle += 1;
                tokio::time::sleep(Duration::from_millis(25)).await;
            }
        }
        Ok(self.notifier.sent())
    }
}

pub fn subjects(sent: &[Notification]) -> Vec<&str> {
    let mut subjects: Vec<&str> = sent
        .iter()
        .map(|notification| notification.subject.as_str())
        .collect();
    subjects.sort_unstable();
    subjects
}
