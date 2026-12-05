import { Button } from '../../ui/Button';
import { Kpi, KpiRow } from '../../ui/Kpi';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { EmptyState } from '../../ui/states';
import { Table } from '../../ui/Table';
import type { Allocation, BookingPool, Drift, HeldBooking, UnreadNamespace } from './api';
import { clockTime, span, stateLabels } from './format';
import { LendingPanel } from './LendingPanel';
import { SliceCards } from './SliceCards';

const driftLabels: Record<Drift['kind'], string> = {
  unadvertised_slices: 'Not advertised',
  unbooked_workload: 'No booking',
};

const poolLabels: Record<HeldBooking['pool'], string> = {
  student: 'Student',
  researcher: 'Researcher',
};

function when(booking: HeldBooking): string {
  return booking.starts_at === null || booking.ends_at === null ? '—' : span(booking.starts_at, booking.ends_at);
}

function DriftReport({ drift, checkedAt }: { drift: readonly Drift[]; checkedAt: string | null }) {
  if (checkedAt === null) {
    return <p className="text-sm text-muted">Not compared with what is running yet. Press Compare with what is running to look for GPUs used without a booking.</p>;
  }
  if (drift.length === 0) {
    return <p className="text-sm text-muted">Everything running on the GPU shares has a booking.</p>;
  }
  return (
    <ul className="flex flex-col divide-y divide-line">
      {drift.map((entry) => (
        <li key={`${entry.kind}:${entry.detail}`} className="flex flex-col gap-1 py-2.5 first:pt-0 last:pb-0">
          <div className="flex items-center gap-2">
            <Pill tone={entry.kind === 'unadvertised_slices' ? 'err' : 'warn'}>{driftLabels[entry.kind]}</Pill>
            <span className="text-xs text-muted">{`First seen ${clockTime(entry.first_seen_at)}`}</span>
          </div>
          <p className="text-sm text-text">{entry.detail}</p>
        </li>
      ))}
    </ul>
  );
}

function UnreadNamespaces({ unread }: { unread: readonly UnreadNamespace[] }) {
  return (
    <Panel title="Namespaces the check could not read">
      <p className="mb-2 text-sm text-text">
        GPUs used by programs in these namespaces are not counted, so unbooked use there may be missed.
      </p>
      <ul className="flex flex-col divide-y divide-line">
        {unread.map((entry) => (
          <li key={entry.namespace} className="flex flex-col gap-1 py-2.5 first:pt-0 last:pb-0">
            <span className="text-sm font-semibold text-ink">{entry.namespace}</span>
            <span className="text-sm text-muted">{entry.reason}</span>
          </li>
        ))}
      </ul>
    </Panel>
  );
}

interface AllocationViewProps {
  allocation: Allocation;
  busy: boolean;
  onRelease: (id: string) => void;
  onLend: (lender: BookingPool, enabled: boolean) => void;
}

export function AllocationView({ allocation, busy, onRelease, onLend }: AllocationViewProps) {
  if (allocation.slices.length === 0) {
    return (
      <EmptyState
        title="No GPU shares are configured"
        detail="The GPU shares are listed in the server configuration file. Ask IT to add them and restart the studio."
      />
    );
  }
  const bookable = allocation.slices.filter((slice) => slice.bookable).length;
  const inUse = allocation.slices.filter((slice) => slice.holding?.state === 'active').length;
  return (
    <div className="flex flex-col gap-4">
      <KpiRow>
        <Kpi
          label="Bookable GPU shares in use"
          value={`${String(inUse)} / ${String(bookable)}`}
          progress={bookable === 0 ? undefined : { value: inUse, max: bookable }}
        />
        <Kpi label="Waiting on standby" value={String(allocation.standby.length)} />
        <Kpi
          label="Unbooked use found"
          value={allocation.last_reconciled_at === null ? '—' : String(allocation.drift.length)}
          {...(allocation.last_reconciled_at === null
            ? {}
            : { detail: `Last compared ${clockTime(allocation.last_reconciled_at)}` })}
        />
      </KpiRow>
      {allocation.unread_namespaces.length === 0 ? null : <UnreadNamespaces unread={allocation.unread_namespaces} />}
      <SliceCards
        slices={allocation.slices}
        compared={allocation.last_reconciled_at !== null}
        busy={busy}
        onRelease={onRelease}
      />
      <Panel title="Bookings today" flush>
        {allocation.bookings.length === 0 ? (
          <p className="p-4 text-sm text-muted">Nobody has booked a GPU share today.</p>
        ) : (
          <Table
            caption="Bookings today"
            rows={allocation.bookings}
            rowKey={(booking) => booking.id}
            columns={[
              { header: 'Who', cell: (booking) => booking.holder_name },
              { header: 'GPU share', cell: (booking) => booking.slice_id ?? '—' },
              { header: 'When', cell: when },
              { header: 'Status', cell: (booking) => <Pill>{stateLabels[booking.state]}</Pill> },
              {
                header: 'Action',
                cell: (booking) =>
                  booking.state === 'confirmed' || booking.state === 'active' ? (
                    <Button
                      aria-label={`Release ${booking.slice_id ?? 'the GPU share'} for ${booking.holder_name}`}
                      disabled={busy}
                      onClick={() => {
                        onRelease(booking.id);
                      }}
                    >
                      Release
                    </Button>
                  ) : null,
              },
            ]}
          />
        )}
      </Panel>
      <LendingPanel lending={allocation.lending} loans={allocation.loans} busy={busy} onSwitch={onLend} />
      <div className="grid gap-4 lg:grid-cols-2">
        <Panel title="Standby queue" flush>
          {allocation.standby.length === 0 ? (
            <p className="p-4 text-sm text-muted">Nobody is waiting for a released slot.</p>
          ) : (
            <Table
              caption="Standby queue"
              rows={allocation.standby}
              rowKey={(booking) => booking.id}
              columns={[
                { header: 'Who', cell: (booking) => booking.holder_name },
                { header: 'Pool', cell: (booking) => poolLabels[booking.pool] },
                { header: 'Waiting since', cell: (booking) => clockTime(booking.created_at) },
              ]}
            />
          )}
        </Panel>
        <Panel title="Unbooked use found">
          <DriftReport drift={allocation.drift} checkedAt={allocation.last_reconciled_at} />
        </Panel>
      </div>
    </div>
  );
}
