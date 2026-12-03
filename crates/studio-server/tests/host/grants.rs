use std::sync::Arc;

use studio_booking::domain::names::{BookingId, Minutes, Pool};
use studio_booking::grants::{Charge, GrantBalance};
use studio_db::TestDb;
use studio_people::GrantLedger;
use studio_plugin::{Clock, ManualClock, UserId};
use studio_server::grants::ApprovedGrants;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::support::TestResult;

const NOW: i64 = 1_796_115_600;

struct Fixture {
    grants: ApprovedGrants,
    clock: Arc<ManualClock>,
    holder: UserId,
    database: TestDb,
}

async fn fixture() -> Result<Fixture, Box<dyn std::error::Error>> {
    let database = TestDb::new().await?;
    let clock = Arc::new(ManualClock::starting_at(
        OffsetDateTime::from_unix_timestamp(NOW)?,
    ));
    let holder = Uuid::now_v7();
    sqlx::query("INSERT INTO users (id, display_name) VALUES ($1, 'Diya Patel')")
        .bind(holder)
        .execute(database.db().pool())
        .await?;
    Ok(Fixture {
        grants: ApprovedGrants::new(
            GrantLedger::new(database.db().pool().clone()),
            clock.clone(),
        ),
        clock,
        holder: UserId::from_uuid(holder),
        database,
    })
}

impl Fixture {
    async fn approve(&self, minutes: i32, expires_in: Duration) -> Result<(), sqlx::Error> {
        let now = self.clock.now();
        sqlx::query(
            "INSERT INTO people_compute_requests
                 (id, student_id, requested_minutes, slice_gb, reason, status, granted_minutes,
                  expires_at, decided_at, created_at, updated_at)
             VALUES ($1, $2, $3, 24, 'Project', 'approved', $3, $4, $5, $5, $5)",
        )
        .bind(Uuid::now_v7())
        .bind(self.holder.as_uuid())
        .bind(minutes)
        .bind(now + expires_in)
        .bind(now)
        .execute(self.database.db().pool())
        .await
        .map(drop)
    }

    async fn student_left(&self) -> Result<Minutes, Box<dyn std::error::Error>> {
        Ok(self.grants.remaining(self.holder, Pool::Student).await?)
    }

    fn charge(&self, minutes: u32) -> Charge {
        Charge {
            booking: BookingId::generate(),
            holder: self.holder,
            pool: Pool::Student,
            minutes: Minutes::new(minutes),
        }
    }
}

#[tokio::test]
async fn a_student_with_no_approved_hours_has_none_to_book() -> TestResult {
    let fixture = fixture().await?;

    assert_eq!(fixture.student_left().await?, Minutes::ZERO);
    Ok(())
}

#[tokio::test]
async fn approved_hours_are_spent_by_bookings_and_each_booking_is_charged_once() -> TestResult {
    let fixture = fixture().await?;
    fixture.approve(300, Duration::days(30)).await?;
    let booking = fixture.charge(90);

    fixture.grants.charge(&booking).await?;
    fixture.grants.charge(&booking).await?;

    assert_eq!(fixture.student_left().await?, Minutes::new(210));
    Ok(())
}

#[tokio::test]
async fn an_expired_grant_cannot_be_booked_against() -> TestResult {
    let fixture = fixture().await?;
    fixture.approve(120, Duration::days(7)).await?;
    fixture.approve(60, Duration::days(40)).await?;
    assert_eq!(fixture.student_left().await?, Minutes::new(180));

    fixture.clock.advance(Duration::days(8));

    assert_eq!(fixture.student_left().await?, Minutes::new(60));
    fixture.clock.advance(Duration::days(40));
    assert_eq!(fixture.student_left().await?, Minutes::ZERO);
    Ok(())
}

#[tokio::test]
async fn a_researcher_starts_with_no_hours_and_spent_hours_survive_a_restart() -> TestResult {
    let fixture = fixture().await?;
    assert_eq!(
        fixture
            .grants
            .remaining(fixture.holder, Pool::Researcher)
            .await?,
        Minutes::ZERO
    );
    fixture.approve(600, Duration::days(30)).await?;
    let booking = Charge {
        pool: Pool::Researcher,
        ..fixture.charge(240)
    };

    fixture.grants.charge(&booking).await?;
    let restarted = ApprovedGrants::new(
        GrantLedger::new(fixture.database.db().pool().clone()),
        fixture.clock.clone(),
    );

    assert_eq!(
        restarted
            .remaining(fixture.holder, Pool::Researcher)
            .await?,
        Minutes::new(360)
    );
    Ok(())
}
