import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../../shell/QueryStatus';
import { ButtonLink } from '../../../ui/Button';
import { PageHead } from '../../../ui/PageHead';
import { Pill } from '../../../ui/Pill';
import { Table } from '../../../ui/Table';
import { EmptyState } from '../../../ui/states';
import { changeWords, historyQuery, outcomeWords, type ClusterActionRecord } from '../api';
import { ConsoleLinks } from '../ConsoleLinks';
import { formatDateTime } from '../../../ui/formatDate';

const columns = [
  {
    header: 'Change',
    cell: (record: ClusterActionRecord) => (
      <span className="flex flex-col gap-0.5">
        <span className="font-medium text-ink">{`${changeWords[record.kind] ?? record.kind} ${record.target}`}</span>
        <span className="text-muted">{record.reason}</span>
      </span>
    ),
  },
  {
    header: 'Result',
    cell: (record: ClusterActionRecord) => (
      <span className="flex max-w-[40ch] flex-col items-start gap-1">
        <Pill tone={outcomeWords[record.outcome].tone}>{outcomeWords[record.outcome].label}</Pill>
        <span className="text-muted">{record.detail}</span>
      </span>
    ),
  },
  {
    header: 'Made by',
    cell: (record: ClusterActionRecord) => (
      <span className="flex flex-col gap-0.5">
        <span>{record.by.display_name ?? 'Unknown person'}</span>
        <span className="whitespace-nowrap text-muted">{formatDateTime(record.at)}</span>
      </span>
    ),
  },
];

export default function HistoryPage() {
  const history = useQuery(historyQuery);
  return (
    <>
      <PageHead
        title="Change history"
        subtitle="Every change made from this console, with its reason and result."
      />
      <ConsoleLinks />
      <QueryStatus query={history} loading="Loading the change history" failure="The change history could not be loaded">
        {(records) =>
          records.length === 0 ? (
            <EmptyState
              title="No change has been made from the console yet"
              detail="Changes such as pausing a server or restarting a service appear here with their reason."
              action={
                <ButtonLink variant="primary" to="/clusterops/servers">
                  Go to the servers
                </ButtonLink>
              }
            />
          ) : (
            <Table caption="Changes made from the console" columns={columns} rows={records} rowKey={(record) => record.id} />
          )
        }
      </QueryStatus>
    </>
  );
}
