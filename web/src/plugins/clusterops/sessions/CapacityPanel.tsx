import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../../shell/QueryStatus';
import { Kpi, KpiRow } from '../../../ui/Kpi';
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

function Capacity({ capacity }: { capacity: ClusterCapacity }) {
  const { sessions, slices } = capacity;
  return (
    <div className="flex flex-col gap-4">
      <KpiRow>
        <Kpi
          label="aiDAPTIV sessions in use"
          value={`${String(sessions.in_use)} of ${String(sessions.total)}`}
          detail={`${String(sessions.free)} free`}
          progress={sessions.total === 0 ? undefined : { value: sessions.in_use, max: sessions.total }}
        />
        <Kpi label="GPU shares for the researcher model" value={String(slices.researcher_model)} />
        <Kpi label="GPU shares for studio bookings" value={String(slices.bookings)} />
        <Kpi label="GPU shares for aiDAPTIV" value={String(slices.aidaptiv)} />
        <Kpi
          label="Free GPU shares"
          value={`${String(slices.free)} of ${String(slices.total)}`}
          detail={`${String(slices.other)} used by other work`}
        />
      </KpiRow>
      {slices.servers.length === 0 ? (
        <p className="text-sm text-muted">No researcher server was found, so the GPU shares could not be counted.</p>
      ) : (
        <p className="text-sm text-muted">GPU shares counted on {slices.servers.join(', ')}.</p>
      )}
      {sessions.holders.length === 0 ? (
        <p className="text-sm text-muted">No offload drives are set in the session settings.</p>
      ) : (
        <Table
          caption="Who holds each offload drive"
          columns={holderColumns}
          rows={sessions.holders}
          rowKey={(holder) => holder.slot}
        />
      )}
      {sessions.without_slot.length === 0 ? null : (
        <p className="text-sm text-text">
          Running without an offload drive: {sessions.without_slot.join(', ')}
        </p>
      )}
      {capacity.drives.length === 0 ? null : (
        <Table
          caption="Offload drive space"
          columns={driveColumns}
          rows={capacity.drives}
          rowKey={(drive) => drive.claim}
        />
      )}
      <p className="text-sm">
        <a href={capacity.dashboard} target="_blank" rel="noreferrer">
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
