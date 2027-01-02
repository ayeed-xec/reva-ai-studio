import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../../shell/QueryStatus';
import { Meter } from '../../../ui/Meter';
import { Panel } from '../../../ui/Panel';
import { Table, type Column } from '../../../ui/Table';
import { capacityQuery, type ClusterCapacity, type OffloadDrive, type OffloadSlotHolder } from '../api';

const notReported = 'Not reported';

function gigabytes(bytes: number) {
  return `${(bytes / 1000 ** 3).toFixed(0)} GB`;
}

function driveUse(drive: OffloadDrive) {
  if (drive.used_bytes === null || drive.capacity_bytes === null) {
    return notReported;
  }
  return `${gigabytes(drive.used_bytes)} of ${gigabytes(drive.capacity_bytes)}`;
}

const holderColumns: readonly Column<OffloadSlotHolder>[] = [
  { header: 'Offload drive', cell: (holder) => <span className="font-mono">{holder.slot}</span> },
  { header: 'Held by', cell: (holder) => holder.user ?? 'Free' },
];

const driveColumns: readonly Column<OffloadDrive>[] = [
  { header: 'Offload drive', cell: (drive) => <span className="font-mono">{drive.claim}</span> },
  { header: 'Space used', cell: driveUse },
];

function ShareUse({ label, count }: { label: string; count: number }) {
  return (
    <>
      <dt className="text-muted">{label}</dt>
      <dd className="text-right text-text tabular-nums">{String(count)}</dd>
    </>
  );
}

function Capacity({ capacity }: { capacity: ClusterCapacity }) {
  const { sessions, slices } = capacity;
  return (
    <div className="flex flex-col gap-6">
      <div className="grid gap-x-10 gap-y-6 lg:grid-cols-2">
        <div className="flex flex-col gap-2">
          <p className="text-sm text-muted">aiDAPTIV sessions in use</p>
          <p className="flex items-baseline justify-between gap-3">
            <span className="text-lg font-medium text-ink tabular-nums">{`${String(sessions.in_use)} of ${String(sessions.total)}`}</span>
            <span className="text-sm text-muted">{`${String(sessions.free)} free`}</span>
          </p>
          {sessions.total === 0 ? null : (
            <Meter label="aiDAPTIV sessions in use" value={sessions.in_use} max={sessions.total} />
          )}
        </div>
        <div className="flex flex-col gap-2">
          <p className="text-sm text-muted">Free GPU shares</p>
          <p className="text-lg font-medium text-ink tabular-nums">{`${String(slices.free)} of ${String(slices.total)}`}</p>
          <dl className="grid grid-cols-[minmax(0,1fr)_auto] gap-x-4 gap-y-1 text-sm">
            <ShareUse label="Researcher model" count={slices.researcher_model} />
            <ShareUse label="Studio bookings" count={slices.bookings} />
            <ShareUse label="aiDAPTIV" count={slices.aidaptiv} />
            <ShareUse label="Other work" count={slices.other} />
          </dl>
          <p className="text-xs text-muted">
            {slices.servers.length === 0
              ? 'No researcher server was found, so the GPU shares could not be counted.'
              : `Counted on ${slices.servers.join(', ')}.`}
          </p>
        </div>
      </div>
      {sessions.without_slot.length === 0 ? null : (
        <p className="text-sm text-text">
          Running without an offload drive: {sessions.without_slot.join(', ')}
        </p>
      )}
      <div className="-mx-6 grid items-start gap-y-6 lg:grid-cols-2">
        {sessions.holders.length === 0 ? (
          <p className="px-6 text-sm text-muted">No offload drives are set in the session settings.</p>
        ) : (
          <Table
            caption="Who holds each offload drive"
            columns={holderColumns}
            rows={sessions.holders}
            rowKey={(holder) => holder.slot}
          />
        )}
        {capacity.drives.length === 0 ? null : (
          <Table
            caption="Offload drive space"
            columns={driveColumns}
            rows={capacity.drives}
            rowKey={(drive) => drive.claim}
          />
        )}
      </div>
      <p className="text-sm">
        <a
          className="font-medium text-action underline-offset-2 hover:underline"
          href={capacity.dashboard} target="_blank" rel="noreferrer">
          Open the NVMe Offload dashboard in Grafana
        </a>
      </p>
    </div>
  );
}

export function CapacityPanel() {
  const capacity = useQuery(capacityQuery);
  return (
    <Panel title="aiDAPTIV capacity">
      <QueryStatus query={capacity} loading="Counting the aiDAPTIV sessions" failure="The capacity could not be read">
        {(current) => <Capacity capacity={current} />}
      </QueryStatus>
    </Panel>
  );
}
