import { useQuery } from '@tanstack/react-query';
import { Link } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { Pill } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { assignedLabsQuery } from './api';
import { formatMoment, statusLabels } from './labels';

export default function LabListPage() {
  const labs = useQuery(assignedLabsQuery);
  return (
    <>
      <PageHead title="My labs" subtitle="Labs your faculty have opened for you. Open a lab to work in its notebook." />
      <QueryStatus query={labs} loading="Loading your labs" failure="Your labs could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <EmptyState
              title="No labs are open yet"
              detail="A lab appears here when your faculty publish it to your batch and its opening time has passed. If your faculty told you a lab is ready, check that you are signed in with your REVA account, or ask them."
              action={<ButtonLink to="/">Back to home</ButtonLink>}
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
                      {lab.title}
                      <span className="ml-2 font-normal text-muted">{lab.slug}</span>
                    </Link>
                  ),
                },
                { header: 'Batch', cell: (lab) => lab.batch_name },
                { header: 'Due', cell: (lab) => formatMoment(lab.due_at) },
                {
                  header: 'Status',
                  cell: (lab) => <Pill tone={statusLabels[lab.status].tone}>{statusLabels[lab.status].label}</Pill>,
                },
                {
                  header: 'Open',
                  cell: (lab) => (
                    <ButtonLink variant="primary" to={`/notebooks/${lab.lab_id}`}>
                      {`Open notebook for ${lab.title}`}
                    </ButtonLink>
                  ),
                },
              ]}
            />
          )
        }
      </QueryStatus>
    </>
  );
}
