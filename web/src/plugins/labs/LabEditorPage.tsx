import { useQuery } from '@tanstack/react-query';
import { useParams } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { labQuery, type LabAssignment } from './api';
import { formatMoment, formatPeriod } from './labels';
import { PublishPanel } from './PublishPanel';
import { VersionPanel } from './VersionPanel';

function Assignments({ assignments }: { assignments: readonly LabAssignment[] }) {
  return (
    <Panel title="Assignments" flush>
      <div className="p-4">
        {assignments.length === 0 ? (
          <p className="text-sm text-muted">Not published to any cohort yet.</p>
        ) : (
          <Table
            caption="Assignments"
            rows={assignments}
            rowKey={(assignment) => assignment.id}
            columns={[
              { header: 'Version', cell: (assignment) => assignment.version, numeric: true },
              { header: 'Cohort', cell: (assignment) => <span className="font-mono text-xs">{assignment.cohort_id}</span> },
              {
                header: 'Class',
                cell: (assignment) =>
                  assignment.class_slot === null
                    ? 'Self-paced'
                    : `${assignment.class_slot.name}, ${formatPeriod(assignment.class_slot.starts_at, assignment.class_slot.ends_at)}`,
              },
              {
                header: 'GPU slice',
                cell: (assignment) =>
                  assignment.capacity === 'reserved' ? <Pill tone="info">Reserved</Pill> : <Pill tone="ok">Ready</Pill>,
              },
              { header: 'Opens', cell: (assignment) => formatMoment(assignment.opens_at) },
              { header: 'Due', cell: (assignment) => formatMoment(assignment.due_at) },
            ]}
          />
        )}
      </div>
    </Panel>
  );
}

export default function LabEditorPage() {
  const { labId = '' } = useParams();
  const lab = useQuery(labQuery(labId));
  return (
    <QueryStatus query={lab} loading="Loading the lab" failure="The lab could not be loaded">
      {(detail) => {
        const [latest, ...earlier] = detail.versions;
        return (
          <div className="flex flex-col gap-4">
            <PageHead
              title={`${detail.slug} · ${detail.title}`}
              {...(detail.summary === '' ? {} : { subtitle: detail.summary })}
              actions={<ButtonLink to="/teaching/labs">All labs</ButtonLink>}
            />
            {latest === undefined ? null : (
              <>
                <VersionPanel key={latest.number} lab={detail.id} version={latest} />
                <PublishPanel key={`publish-${String(latest.number)}`} lab={detail} version={latest} />
              </>
            )}
            <Assignments assignments={detail.assignments} />
            {earlier.length === 0 ? null : (
              <Panel title="Earlier versions">
                <ul className="flex flex-col gap-1 text-sm">
                  {earlier.map((version) => (
                    <li key={version.number}>
                      Version {version.number}
                      {version.published_at === null ? ', draft' : `, published ${formatMoment(version.published_at)}`}
                      {`, ${String(version.files.length)} ${version.files.length === 1 ? 'file' : 'files'}`}
                    </li>
                  ))}
                </ul>
              </Panel>
            )}
          </div>
        );
      }}
    </QueryStatus>
  );
}
