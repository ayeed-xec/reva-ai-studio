import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { Meter } from '../../ui/Meter';
import { PageHead } from '../../ui/PageHead';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { size, usageQuery, type Usage } from './api';

type PersonUsage = Usage['people'][number];

export default function UsagePage() {
  const usage = useQuery(usageQuery);
  return (
    <>
      <PageHead
        title="Dataset storage"
        subtitle="How much each person stores, largest first."
        actions={<ButtonLink to="/admin/requests">Open requests</ButtonLink>}
      />
      <QueryStatus query={usage} loading="Loading storage use" failure="Storage use could not be loaded">
        {({ people, total_bytes }) =>
          people.length === 0 ? (
            <EmptyState title="Nobody stores datasets yet" detail="People appear here once they add a dataset." />
          ) : (
            <div className="flex flex-col gap-3">
              <p className="text-base text-text">
                All datasets together use <strong>{size(total_bytes)}</strong>.
              </p>
              <Table
                caption="Dataset storage by person"
                rows={[...people].sort((one, other) => other.used_bytes - one.used_bytes)}
                rowKey={(person) => person.person_id}
                columns={[
                  { header: 'Person', cell: (person: PersonUsage) => <span className="font-medium text-ink">{person.name}</span> },
                  { header: 'Datasets', numeric: true, cell: (person: PersonUsage) => String(person.datasets) },
                  {
                    header: 'Used',
                    cell: (person: PersonUsage) => (
                      <div className="grid gap-1.5">
                        <Meter label={`Storage used by ${person.name}`} value={person.used_bytes} max={person.limit_bytes} />
                        <span className="text-xs whitespace-nowrap text-muted">
                          {size(person.used_bytes)} of {size(person.limit_bytes)}
                        </span>
                      </div>
                    ),
                  },
                ]}
              />
            </div>
          )
        }
      </QueryStatus>
    </>
  );
}
