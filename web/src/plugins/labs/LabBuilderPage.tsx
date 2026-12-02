import { useQuery } from '@tanstack/react-query';
import { Link } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { myLabsQuery } from './api';
import { ClassSlotsPanel } from './ClassSlotsPanel';
import { NewLabForm } from './NewLabForm';

function MyLabs() {
  const labs = useQuery(myLabsQuery);
  return (
    <Panel title="Your labs" flush>
      <div className="p-4">
        <QueryStatus query={labs} loading="Loading your labs" failure="Your labs could not be loaded">
          {(list) =>
            list.length === 0 ? (
              <p className="text-sm text-muted">You have not built a lab yet. Start one with the form below.</p>
            ) : (
              <Table
                caption="Your labs"
                rows={list}
                rowKey={(lab) => lab.id}
                columns={[
                  {
                    header: 'Lab',
                    cell: (lab) => (
                      <Link to={`/teaching/labs/${lab.id}`} className="font-semibold text-action">
                        {lab.slug} · {lab.title}
                      </Link>
                    ),
                  },
                  {
                    header: 'Latest version',
                    cell: (lab) => (
                      <span className="flex items-center gap-2">
                        {lab.latest_version}
                        {lab.latest_published ? <Pill tone="ok">Published</Pill> : <Pill tone="info">Draft</Pill>}
                      </span>
                    ),
                  },
                  {
                    header: 'Assigned to',
                    cell: (lab) => `${String(lab.assignments)} ${lab.assignments === 1 ? 'cohort' : 'cohorts'}`,
                    numeric: true,
                  },
                ]}
              />
            )
          }
        </QueryStatus>
      </div>
    </Panel>
  );
}

export default function LabBuilderPage() {
  return (
    <div className="flex flex-col gap-4">
      <PageHead
        title="Lab builder"
        subtitle="Build a lab, upload its notebook and checks, and publish it to a cohort. Published versions never change."
      />
      <MyLabs />
      <NewLabForm />
      <ClassSlotsPanel />
    </div>
  );
}
