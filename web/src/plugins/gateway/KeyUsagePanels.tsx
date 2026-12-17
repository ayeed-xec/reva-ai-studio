import { keepPreviousData, useQuery } from '@tanstack/react-query';
import { Link } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { Panel } from '../../ui/Panel';
import { Table } from '../../ui/Table';
import { keyUsageQuery, type AccessKeyUsage } from './keysApi';
import { tokens } from './usageApi';

interface KeyUsagePanelsProps {
  from: string | undefined;
  to: string | undefined;
}

function requests(usage: AccessKeyUsage) {
  const count = tokens(usage.requests);
  return usage.refused === 0 ? count : `${count} (${tokens(usage.refused)} refused)`;
}

function nothing() {
  return <p className="p-4 text-sm text-muted">No access key was used in this range.</p>;
}

export function KeyUsagePanels({ from, to }: KeyUsagePanelsProps) {
  const usage = useQuery({ ...keyUsageQuery(from, to), placeholderData: keepPreviousData });
  return (
    <QueryStatus query={usage} loading="Loading access key usage" failure="Access key usage could not be loaded">
      {(report) => (
        <div className="grid gap-4 lg:grid-cols-2">
          <Panel
            title="By access key"
            description="Requests made from people's own code and tools."
            actions={
              <Link to="/admin/access-keys" className="text-sm text-action">
                Everyone&apos;s access keys
              </Link>
            }
            flush
          >
            {report.by_key.length === 0 ? (
              nothing()
            ) : (
              <Table
                caption="Tokens by access key"
                rows={report.by_key}
                rowKey={(line) => line.id}
                columns={[
                  { header: 'Key', cell: (line) => line.name },
                  { header: 'Held by', cell: (line) => line.owner ?? 'Someone no longer in the studio' },
                  { header: 'Requests', numeric: true, cell: requests },
                  { header: 'Tokens', numeric: true, cell: (line) => tokens(line.input_tokens + line.output_tokens) },
                ]}
              />
            )}
          </Panel>
          <Panel title="By person through access keys" description="All of a person's keys together." flush>
            {report.by_person.length === 0 ? (
              nothing()
            ) : (
              <Table
                caption="Access key tokens by person"
                rows={report.by_person}
                rowKey={(line) => line.user_id}
                columns={[
                  {
                    header: 'Person',
                    cell: (line) => (
                      <Link to={`/admin/usage/people/${line.user_id}`} className="text-action">
                        {line.name ?? 'Someone no longer in the studio'}
                      </Link>
                    ),
                  },
                  { header: 'Role', cell: (line) => line.role ?? 'No role' },
                  { header: 'Keys used', numeric: true, cell: (line) => tokens(line.keys) },
                  { header: 'Requests', numeric: true, cell: requests },
                  { header: 'Tokens', numeric: true, cell: (line) => tokens(line.input_tokens + line.output_tokens) },
                ]}
              />
            )}
          </Panel>
          {report.truncated ? (
            <p className="text-sm text-muted lg:col-span-2">Only the keys that used the most tokens are listed.</p>
          ) : null}
        </div>
      )}
    </QueryStatus>
  );
}
