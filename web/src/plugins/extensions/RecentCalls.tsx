import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { Table, type Column } from '../../ui/Table';
import { callsQuery, type InstallationCall } from './api';
import { formatDateTime } from '../../ui/formatDate';

const columns: readonly Column<InstallationCall>[] = [
  {
    header: 'Call',
    cell: (call) => (
      <div className="flex flex-col gap-0.5">
        <span className="break-all text-ink">{`${call.method} ${call.path}`}</span>
        <span className="text-xs break-all text-muted">{call.actor_id ?? 'The add-on itself'}</span>
      </div>
    ),
  },
  { header: 'Time', cell: (call) => formatDateTime(call.at) },
  { header: 'Result', cell: (call) => (call.status === null ? 'No answer' : String(call.status)), numeric: true },
];

export function RecentCalls({ installationId, name }: { installationId: string; name: string }) {
  const calls = useQuery(callsQuery(installationId));
  return (
    <QueryStatus query={calls} loading="Loading recent calls" failure="The recent calls could not be loaded">
      {(list) =>
        list.length === 0 ? (
          <p className="px-6 text-sm text-muted">No calls yet. They appear here when people open its pages.</p>
        ) : (
          <Table
            caption={`Recent calls to ${name}`}
            columns={columns}
            rows={list}
            rowKey={(call) => `${call.at} ${call.method} ${call.path}`}
          />
        )
      }
    </QueryStatus>
  );
}
