use std::collections::BTreeSet;
use std::sync::{PoisonError, RwLock};

use sqlx::PgPool;
use studio_compute::node::UnreadNamespace;
use studio_compute::provider::ComputeError;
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
    let mut namespaces = desk.settings.reconcile_namespaces.clone();
    namespaces.push(desk.settings.sessions.namespace.clone());
    let reading = sessions::nodes(desk.compute.as_ref(), &namespaces).await?;
    let nodes = reading.nodes;
    let mut unread = reading.unread;
    let mut workloads = Vec::new();
    for namespace in &desk.settings.reconcile_namespaces {
        match sessions::running(desk.compute.as_ref(), namespace).await {
            Ok(found) => workloads.extend(found),
            Err(
                error @ (ComputeError::Forbidden { .. } | ComputeError::NamespaceNotAllowed(_)),
            ) => {
                if !unread.iter().any(|entry| entry.namespace == *namespace) {
                    unread.push(UnreadNamespace {
                        namespace: namespace.clone(),
                        reason: error.to_string(),
                    });
                }
            }
            Err(error) => return Err(error.into()),
        }
    }
    for entry in &unread {
        tracing::warn!(namespace = %entry.namespace, reason = %entry.reason, "a namespace could not be read while checking GPU slices");
    }
    desk.last_check.record(unread);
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

#[derive(Default)]
pub struct LastCheck(RwLock<Vec<UnreadNamespace>>);

impl LastCheck {
    pub fn record(&self, unread: Vec<UnreadNamespace>) {
        *self.0.write().unwrap_or_else(PoisonError::into_inner) = unread;
    }

    pub fn unread(&self) -> Vec<UnreadNamespace> {
        self.0
            .read()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}
