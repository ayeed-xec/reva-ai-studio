import { useQuery } from '@tanstack/react-query';
import { Link } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { PageHead } from '../../ui/PageHead';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { assignedLabsQuery } from './api';
import { formatMoment, formatPeriod, runtimeLabels } from './labels';

export default function LabListPage() {
  const labs = useQuery(assignedLabsQuery);
  return (
    <>
      <PageHead title="Labs" subtitle="Labs your faculty have opened for you, soonest due first." />
      <QueryStatus query={labs} loading="Loading your labs" failure="Your labs could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <EmptyState
              title="No labs are open yet"
              detail="A lab appears here when your faculty publish it to your class and its opening time has passed."
            />
          ) : (
            <Table
              caption="Open labs"
              rows={list}
              rowKey={(lab) => lab.assignment_id}
              columns={[
                {
                  header: 'Lab',
                  cell: (lab) => (
                    <Link to={`/labs/${lab.assignment_id}`} className="font-semibold text-action">
                      {lab.slug} · {lab.title}
                    </Link>
                  ),
                },
                { header: 'Runs', cell: (lab) => runtimeLabels[lab.runtime] },
                {
                  header: 'Class',
                  cell: (lab) =>
                    lab.class_slot === null
                      ? 'Self-paced'
                      : `${lab.class_slot.name}, ${formatPeriod(lab.class_slot.starts_at, lab.class_slot.ends_at)}`,
                },
                { header: 'Due', cell: (lab) => formatMoment(lab.due_at) },
              ]}
            />
          )
        }
      </QueryStatus>
    </>
  );
}
