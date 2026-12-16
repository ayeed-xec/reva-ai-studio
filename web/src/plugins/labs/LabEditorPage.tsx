import { useQuery } from '@tanstack/react-query';
import { Link, useParams } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { labQuery, type LabAssignment, type LabDetail } from './api';
import { batchName, formatMoment, formatPeriod } from './labels';
import { libraryComparePath, libraryLabPath } from './libraryLabels';
import { ExperimentsPanel } from './ExperimentsPanel';
import { PublishPanel } from './PublishPanel';
import { Steps } from './Steps';
import { TeamPanel } from './TeamPanel';
import { useBatchChoices, useLabRights } from './useLabRights';
import { TrialHistory } from './TrialPanel';
import { VersionPanel } from './VersionPanel';

function Assignments({ assignments }: { assignments: readonly LabAssignment[] }) {
  const batches = useBatchChoices();
  const names = new Map((batches.data ?? []).map((batch) => [batch.id, batch.name]));
  return (
    <Panel
      title="Published to"
      flush
      actions={<ButtonLink to="/grading/review">Grading</ButtonLink>}
    >
      <div className="p-4">
        {assignments.length === 0 ? (
          <p className="text-sm text-muted">Not published to any batch yet. Use Publish to a batch above.</p>
        ) : (
          <Table
            caption="Published to"
            rows={assignments}
            rowKey={(assignment) => assignment.id}
            columns={[
              { header: 'Version', cell: (assignment) => assignment.version, numeric: true },
              { header: 'Batch', cell: (assignment) => batchName(names, assignment.cohort_id) },
              {
                header: 'Class session',
                cell: (assignment) =>
                  assignment.class_slot === null
                    ? 'Self-paced'
                    : `${assignment.class_slot.name}, ${formatPeriod(assignment.class_slot.starts_at, assignment.class_slot.ends_at)}`,
              },
              {
                header: 'GPU share',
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

function LibrarySource({ source }: { source: NonNullable<LabDetail['library']> }) {
  return (
    <section aria-label="From the lab library" className="flex flex-col gap-1 rounded-box border border-line bg-side px-3.5 py-3 text-sm text-text">
      <p>
        {'From the lab library: '}
        <Link to={libraryLabPath(source.id, source.version)} className="font-semibold text-action">
          {`${source.title} (${source.id})`}
        </Link>
        {`, library version ${String(source.version)}.`}
      </p>
      {source.latest_version > source.version ? (
        <p className="flex flex-wrap items-center gap-2">
          <span className="font-medium text-ink">A newer library version is available</span>
          <Link to={libraryComparePath(source.id, source.version, source.latest_version)} className="font-semibold text-action">
            Compare
          </Link>
          <span className="text-muted">Your lab is not changed unless you choose to update it.</span>
        </p>
      ) : (
        <p className="text-muted">Changes in the library never overwrite your lab.</p>
      )}
    </section>
  );
}

function stepOf(detail: LabDetail) {
  if (detail.assignments.length > 0) {
    return 4;
  }
  return detail.team.length === 0 ? 2 : 3;
}

export default function LabEditorPage() {
  const { labId = '' } = useParams();
  const lab = useQuery(labQuery(labId));
  return (
    <QueryStatus query={lab} loading="Loading the lab" failure="The lab could not be loaded">
      {(detail) => <LabEditor detail={detail} />}
    </QueryStatus>
  );
}

function LabEditor({ detail }: { detail: LabDetail }) {
  const { canEdit, canManage } = useLabRights(detail.id);
  const [latest, ...earlier] = detail.versions;
  const publishable = canEdit ? latest : detail.versions.find((version) => version.published_at !== null);
  return (
    <div className="flex flex-col gap-4">
      <PageHead
        title={`${detail.title} · ${detail.slug}`}
        {...(detail.summary === '' ? {} : { subtitle: detail.summary })}
        actions={<ButtonLink to="/teaching/labs">All labs</ButtonLink>}
      />
      {detail.library === null ? null : <LibrarySource source={detail.library} />}
      <Steps current={stepOf(detail)} />
      <TeamPanel lab={detail} canManage={canManage} />
      {latest === undefined ? null : (
        <VersionPanel key={latest.number} lab={detail.id} version={latest} canEdit={canEdit} />
      )}
      {latest === undefined ? null : (
        <ExperimentsPanel key={`experiments-${String(latest.number)}`} lab={detail} version={latest} canEdit={canEdit} />
      )}
      {publishable === undefined ? (
        <Panel title="Publish to a batch">
          <p className="text-sm text-muted">
            The lead of this lab has not published it yet. You can publish it to your batch once they have.
          </p>
        </Panel>
      ) : (
        <PublishPanel key={`publish-${String(publishable.number)}`} lab={detail} version={publishable} />
      )}
      <Assignments assignments={detail.assignments} />
      <TrialHistory trials={detail.trials} />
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
}
