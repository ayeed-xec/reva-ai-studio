use sqlx::PgConnection;
use studio_compute::workload::WorkloadPhase;
use time::OffsetDateTime;

use crate::desk::Desk;
use crate::domain::drift::booked;
use crate::domain::lifecycle::BookingState;
use crate::domain::names::BookingId;
use crate::domain::slice::Slice;
use crate::error::BookingError;
use crate::sessions;
use crate::store;

pub(crate) struct LiveShares {
    pub(crate) bookable: u32,
    pub(crate) held_elsewhere: u32,
}

pub(crate) async fn live_shares(desk: &Desk, slice: &Slice) -> Option<LiveShares> {
    let compute = desk.compute.as_ref();
    let mut namespaces = desk.settings.reconcile_namespaces.clone();
    namespaces.push(desk.settings.sessions.namespace.clone());
    let reading = sessions::nodes(compute, &namespaces)
        .await
        .inspect_err(|error| tracing::warn!(%error, "GPU shares could not be counted; the booking is not checked against them"))
        .ok()?;
    let Some(gpu) = reading
        .nodes
        .iter()
        .filter(|node| node.name == slice.node)
        .flat_map(|node| &node.gpus)
        .find(|gpu| gpu.resource == slice.resource)
    else {
        tracing::warn!(slice = %slice.id, "the cluster does not report the slice's GPU resource; the booking is not checked against it");
        return None;
    };
    let own: u32 = sessions::running(compute, &desk.settings.sessions.namespace)
        .await
        .inspect_err(|error| tracing::warn!(%error, "booked sessions could not be listed; the booking is not checked against GPU shares"))
        .ok()?
        .iter()
        .filter(|workload| {
            booked(workload).is_some()
                && workload.scheduled_on.as_ref() == Some(&slice.node)
                && !matches!(
                    workload.phase,
                    WorkloadPhase::Succeeded | WorkloadPhase::Failed(_)
                )
        })
        .filter_map(|workload| workload.spec.gpu.as_ref())
        .filter(|gpu| gpu.resource == slice.resource)
        .map(|gpu| gpu.count.get())
        .fold(0, u32::saturating_add);
    let held_elsewhere = gpu.in_use.saturating_sub(own);
    Some(LiveShares {
        bookable: gpu.allocatable.saturating_sub(held_elsewhere),
        held_elsewhere,
    })
}

pub(crate) async fn fits(
    connection: &mut PgConnection,
    slice: &Slice,
    live: &LiveShares,
    states: &[BookingState],
    from: OffsetDateTime,
    to: OffsetDateTime,
    besides: Option<BookingId>,
) -> Result<bool, BookingError> {
    let taken = store::live_on_resource(connection, slice, states, from, to, besides).await?;
    Ok(taken < i64::from(live.bookable))
}
