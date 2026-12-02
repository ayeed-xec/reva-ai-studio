import { Pill, type PillTone } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import type { AuditEntry } from './api';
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
      columns={[
        { header: 'Time', cell: (entry) => formatMoment(entry.at) },
        { header: 'Who', cell: (entry) => (entry.actor === null ? 'Not signed in' : personName(entry.actor)) },
        {
          header: 'Action',
          cell: (entry) => <span className="font-mono">{`${entry.method} ${entry.path}`}</span>,
        },
        { header: 'Area', cell: (entry) => entry.plugin ?? 'Sign-in and host' },
        { header: 'Result', cell: (entry) => <ResultPill status={entry.status} /> },
      ]}
    />
  );
}
