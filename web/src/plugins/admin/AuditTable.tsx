import { Pill, type PillTone } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { areaName, type AuditEntry } from './api';
import { formatMoment, personName } from './people';

function result(status: number | null): { label: string; tone: PillTone } {
  if (status === null) {
    return { label: 'No answer recorded', tone: 'neutral' };
  }
  if (status < 400) {
    return { label: `Done ${String(status)}`, tone: 'ok' };
  }
  if (status < 500) {
    return { label: `Refused ${String(status)}`, tone: 'warn' };
  }
  return { label: `Failed ${String(status)}`, tone: 'err' };
}

function ResultPill({ status }: { status: number | null }) {
  const { label, tone } = result(status);
  return <Pill tone={tone}>{label}</Pill>;
}

export function AuditTable({ entries }: { entries: readonly AuditEntry[] }) {
  return (
    <Table
      caption="Audit log entries"
      rows={entries}
      rowKey={(entry) => entry.id}
      detail={(entry) => (
        <span className="font-mono break-all">{`${entry.method} ${entry.path} · request ${entry.request_id}`}</span>
      )}
      columns={[
        { header: 'Time', cell: (entry) => formatMoment(entry.at) },
        { header: 'Who', cell: (entry) => (entry.actor === null ? 'Not signed in' : personName(entry.actor)) },
        {
          header: 'What happened',
          cell: (entry) =>
            entry.target === null ? entry.summary : `${entry.summary} (for ${personName(entry.target)})`,
        },
        { header: 'Area', cell: (entry) => areaName(entry.plugin) },
        { header: 'Result', cell: (entry) => <ResultPill status={entry.status} /> },
      ]}
    />
  );
}
