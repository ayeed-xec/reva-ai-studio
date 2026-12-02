use std::collections::BTreeSet;

use sqlx::PgPool;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::desk::Desk;
use crate::domain::drift::{Drift, booked, find_drift};
use crate::domain::names::BookingId;
use crate::error::BookingError;
use crate::sessions;
use crate::store;

pub async fn seed_slices(
    desk: &Desk,
    db: &PgPool,
    now: OffsetDateTime,
) -> Result<(), BookingError> {
    let mut transaction = db.begin().await?;
    for slice in &desk.settings.slices {
        store::upsert_slice(&mut *transaction, slice, now).await?;
    }
    let configured: Vec<String> = desk
        .settings
        .slices
        .iter()
        .map(|slice| slice.id.to_string())
        .collect();
    store::retire_slices_except(&mut *transaction, &configured, now).await?;
    transaction.commit().await?;
    Ok(())
}

pub async fn reconcile(
    desk: &Desk,
    db: &PgPool,
    now: OffsetDateTime,
) -> Result<Vec<Drift>, BookingError> {
    seed_slices(desk, db, now).await?;
    let nodes = sessions::nodes(desk.compute.as_ref()).await?;
    let mut workloads = Vec::new();
    for namespace in &desk.settings.reconcile_namespaces {
        workloads.extend(sessions::running(desk.compute.as_ref(), namespace).await?);
    }
    let labelled: Vec<Uuid> = workloads
        .iter()
        .filter_map(booked)
        .map(BookingId::as_uuid)
        .collect();
    let known: BTreeSet<BookingId> = store::bookings_by_id(db, &labelled)
        .await?
        .into_iter()
        .map(|booking| booking.id)
        .collect();
    let drift = find_drift(&desk.settings.slices, &nodes, &workloads, &known);
    let mut transaction = db.begin().await?;
    store::replace_drift(&mut transaction, &drift, now).await?;
    store::record_reconciliation(&mut *transaction, drift.len(), now).await?;
    transaction.commit().await?;
    Ok(drift)
}
