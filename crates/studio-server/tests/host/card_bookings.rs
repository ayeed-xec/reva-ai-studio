use sqlx::PgPool;
use studio_booking::domain::cards::{Card, Size};
use studio_booking::domain::names::SliceId;
use studio_db::TestDb;
use studio_finetune::booking::{BookingId, Bookings};
use studio_plugin::UserId;
use studio_ports::gpu::{GpuDevice, NodeName};
use studio_server::bookings::PgBookings;
use studio_server::bookings::card_slice;
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

use crate::support::TestResult;

fn card(id: &str, node: &str, gpu: u8, serving: &str) -> Result<Card, Box<dyn std::error::Error>> {
    Ok(Card {
        id: SliceId::new(id.to_owned()).map_err(|invalid| invalid.0)?,
        node: NodeName::new(node)?,
        gpu_index: gpu,
        engine: format!("engine-{id}"),
        serving_layout: serving.to_owned(),
        lendable: true,
        lab: false,
    })
}

async fn person(pool: &PgPool, name: &str) -> Result<UserId, sqlx::Error> {
    let id = Uuid::new_v4();
    sqlx::query("INSERT INTO users (id, display_name) VALUES ($1, $2)")
        .bind(id)
        .bind(name)
        .execute(pool)
        .await?;
    Ok(UserId::from_uuid(id))
}

async fn card_row(pool: &PgPool, id: &str, state: &str, layout: Option<&str>) -> TestResult {
    sqlx::query(
        "INSERT INTO booking_cards (id, state, layout, changed_at, created_at, updated_at) \
         VALUES ($1, $2::booking_card_state, $3::booking_card_size, now(), now(), now()) \
         ON CONFLICT (id) DO UPDATE SET state = EXCLUDED.state, layout = EXCLUDED.layout",
    )
    .bind(id)
    .bind(state)
    .bind(layout)
    .execute(pool)
    .await?;
    Ok(())
}

async fn hold(
    pool: &PgPool,
    user: UserId,
    card: &str,
    size: &str,
    from: OffsetDateTime,
) -> Result<BookingId, sqlx::Error> {
    let id = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO booking_card_holds (id, user_id, card_id, size, lab, starts_at, ends_at, \
         created_at, updated_at) \
         VALUES ($1, $2, $3, $4::booking_card_size, false, $5, $6, $5, $5)",
    )
    .bind(id)
    .bind(user.as_uuid())
    .bind(card)
    .bind(size)
    .bind(from)
    .bind(from + Duration::hours(2))
    .execute(pool)
    .await?;
    Ok(BookingId::from_uuid(id))
}

#[tokio::test]
async fn a_lent_card_hold_is_a_booking_for_its_holder_only() -> TestResult {
    let database = TestDb::new().await?;
    let pool = database.db().pool();
    let cards = vec![
        card("D", "worker-1", 1, "4g.96gb")?,
        card("B", "worker-2", 1, "none")?,
    ];
    let bookings = PgBookings::new(pool.clone()).lending(cards);
    let asha = person(pool, "Asha").await?;
    let bala = person(pool, "Bala").await?;
    let now = OffsetDateTime::from_unix_timestamp(1_799_040_600)?;
    card_row(pool, "D", "reslicing", Some("gb96")).await?;
    let id = hold(pool, asha, "D", "gb96", now - Duration::minutes(5)).await?;

    assert_eq!(bookings.active_for(asha, now).await?, vec![]);
    assert_eq!(Bookings::booking(&bookings, id).await?, None);

    card_row(pool, "D", "lent", Some("gb96")).await?;
    let found = bookings.active_for(asha, now).await?;
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].id, id);
    assert_eq!(found[0].holder, asha);
    assert_eq!(found[0].slice.label, "D");
    assert_eq!(
        found[0].slice.device,
        GpuDevice::whole(NodeName::new("worker-1")?, 1)
    );
    assert_eq!(found[0].slice.resource.as_str(), "nvidia.com/mig-4g.96gb");
    assert_eq!(found[0].slice.memory_gib.get(), 96);
    assert_eq!(
        Bookings::booking(&bookings, id).await?,
        Some(found[0].clone())
    );
    assert_eq!(bookings.active_for(bala, now).await?, vec![]);
    assert_eq!(
        bookings.active_for(asha, now - Duration::hours(1)).await?,
        vec![]
    );

    card_row(pool, "D", "lent", Some("gb48")).await?;
    assert_eq!(bookings.active_for(asha, now).await?, vec![]);

    card_row(pool, "D", "lent", Some("gb96")).await?;
    sqlx::query("UPDATE booking_card_holds SET ended_at = $2 WHERE id = $1")
        .bind(id.as_uuid())
        .bind(now)
        .execute(pool)
        .await?;
    assert_eq!(bookings.active_for(asha, now).await?, vec![]);
    Ok(())
}

#[tokio::test]
async fn a_card_slice_asks_for_the_same_mig_resource_the_session_does() -> TestResult {
    let mig = card_slice(&card("C", "worker-1", 0, "4g.96gb")?, Size::Gb24)?;
    assert_eq!(mig.resource.as_str(), "nvidia.com/mig-1g.24gb");
    assert_eq!(mig.device, GpuDevice::whole(NodeName::new("worker-1")?, 0));
    assert_eq!(mig.memory_gib.get(), 24);

    let whole = card_slice(&card("B", "worker-2", 1, "none")?, Size::Gb96)?;
    assert_eq!(whole.resource.as_str(), Size::Gb96.resource());
    assert_eq!(whole.resource.as_str(), "nvidia.com/mig-4g.96gb");
    assert_eq!(
        whole.device,
        GpuDevice::whole(NodeName::new("worker-2")?, 1)
    );
    assert_eq!(whole.label, "B");
    Ok(())
}
