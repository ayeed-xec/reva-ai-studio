import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { Link, useParams, useSearchParams } from 'react-router';
import { topicOf } from '../../shell/programme';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { LabCover } from '../../ui/LabCover';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { LoadingState } from '../../ui/states';
import { labQuery, type LabAssignment, type LabDetail } from './api';
import { batchName, formatMoment, formatPeriod } from './labels';
import { libraryComparePath, libraryLabPath } from './libraryLabels';
import { CorrectionPanel, ExperimentsPanel } from './ExperimentsPanel';
import { PublishPanel } from './PublishPanel';
import { deviceOf } from './labFilters';
import { nextStep, stepParam, stepsOf } from './labSteps';
import { Steps, type LabStep } from './Steps';
import { TeamPanel } from './TeamPanel';
import { useBatchChoices, useLabRights } from './useLabRights';
import { TrialHistory, TrialPanel } from './TrialPanel';
import { VersionPanel } from './VersionPanel';

function Assignments({ assignments }: { assignments: readonly LabAssignment[] }) {
  const batches = useBatchChoices();
  const names = new Map((batches.data ?? []).map((batch) => [batch.id, batch.name]));
  if (assignments.length === 0) {
    return null;
  }
  return (
    <Panel title="Published to" flush actions={<ButtonLink to="/grading/review">Grading</ButtonLink>}>
      <Table
        caption="Published to"
        rows={assignments}
        rowKey={(assignment) => assignment.id}
        columns={[
          {
            header: 'Batch',
            cell: (assignment) => (
              <div className="flex flex-col gap-0.5">
                <span className="font-medium text-ink">{batchName(names, assignment.cohort_id)}</span>
                <span className="text-muted">
                  {`Version ${String(assignment.version)}, `}
                  {assignment.class_slot === null
                    ? 'self-paced'
                    : `${assignment.class_slot.name}, ${formatPeriod(assignment.class_slot.starts_at, assignment.class_slot.ends_at)}`}
                </span>
              </div>
            ),
          },
          {
            header: 'GPU share',
            cell: (assignment) =>
              assignment.capacity === 'reserved' ? <Pill tone="info">Reserved</Pill> : <Pill tone="ok">Ready</Pill>,
          },
          {
            header: 'Open',
            cell: (assignment) => (
              <div className="flex flex-col gap-0.5 sm:whitespace-nowrap">
                <span>{`Due ${formatMoment(assignment.due_at)}`}</span>
                <span className="text-muted">{`Opens ${formatMoment(assignment.opens_at)}`}</span>
              </div>
            ),
          },
        ]}
      />
    </Panel>
  );
}

function LibrarySource({ source }: { source: NonNullable<LabDetail['library']> }) {
  const newer = source.latest_version > source.version;
  return (
    <section
      aria-label="From the lab library"
      className={`flex flex-wrap items-center justify-between gap-x-8 gap-y-2 text-sm ${newer ? 'rounded-lg bg-side px-5 py-4 text-text' : 'text-muted'}`}
    >
      <p>
        {'From the lab library: '}
        <Link to={libraryLabPath(source.id, source.version)} className="font-medium text-ink hover:text-action">
          {`${source.title} (${source.id})`}
        </Link>
        {`, library version ${String(source.version)}. Library changes never overwrite your lab.`}
      </p>
      {newer ? (
        <p className="flex flex-wrap items-center gap-3">
          <span className="font-medium text-ink">A newer library version is available</span>
          <ButtonLink to={libraryComparePath(source.id, source.version, source.latest_version)}>Compare</ButtonLink>
        </p>
      ) : null}
    </section>
  );
}

function EarlierVersions({ versions }: { versions: LabDetail['versions'] }) {
  if (versions.length === 0) {
    return null;
  }
  return (
    <Panel title="Earlier versions">
      <ul className="flex flex-col gap-2 text-sm">
        {versions.map((version) => (
          <li key={version.number} className="flex flex-wrap justify-between gap-x-6">
            <span className="font-medium text-ink">{`Version ${String(version.number)}`}</span>
            <span className="text-muted">
              {version.published_at === null ? 'Draft' : `Published ${formatMoment(version.published_at)}`}
              {`, ${String(version.files.length)} ${version.files.length === 1 ? 'file' : 'files'}`}
            </span>
          </li>
        ))}
      </ul>
    </Panel>
  );
}

function LabHead({ detail }: { detail: LabDetail }) {
  const topic = topicOf(detail.slug)?.topic;
  const device = deviceOf(detail.slug);
  return (
    <div className="flex flex-wrap items-center gap-x-6 gap-y-4">
      <div className="aspect-[16/10] w-36 shrink-0 overflow-hidden rounded-lg">
        <LabCover lab={detail.id} title={detail.title} />
      </div>
      <div className="flex min-w-0 flex-1 basis-72 flex-col gap-2">
        <PageHead
          title={detail.title}
          {...(detail.summary === '' ? {} : { subtitle: detail.summary })}
          actions={<ButtonLink to="/teaching/labs">All labs</ButtonLink>}
        />
        <p className="flex flex-wrap gap-x-4 text-sm text-muted">
          <span>{detail.slug}</span>
          {topic === undefined ? null : <span>{topic}</span>}
          {device === null ? null : <span>{device}</span>}
        </p>
      </div>
    </div>
  );
}

export default function LabEditorPage() {
  const { labId = '' } = useParams();
  const lab = useQuery(labQuery(labId));
  const { loaded } = useLabRights(labId);
  return (
    <QueryStatus query={lab} loading="Loading the lab" failure="The lab could not be loaded">
      {(detail) => (loaded ? <LabEditor key={detail.id} detail={detail} /> : <LoadingState label="Loading the lab" />)}
    </QueryStatus>
  );
}

function LabEditor({ detail }: { detail: LabDetail }) {
  const rights = useLabRights(detail.id);
  const { canEdit, canManage } = rights;
  const [search, setSearch] = useSearchParams();
  const next = nextStep(detail, rights);
  const [first] = useState<LabStep>(next ?? 'publish');
  const current = stepParam(search.get('step')) ?? first;
  const [latest, ...earlier] = detail.versions;
  const publishable = canEdit ? latest : detail.versions.find((version) => version.published_at !== null);
  const corrects =
    latest?.published_at === null && earlier.some((version) => version.published_at !== null);
  const body = (step: LabStep) => ({
    hidden: step !== current,
    className: 'flex flex-col gap-6',
  });
  return (
    <>
      <LabHead detail={detail} />
      {detail.library === null ? null : <LibrarySource source={detail.library} />}
      <Steps
        steps={stepsOf(detail)}
        current={current}
        next={next}
        onChoose={(step) => {
          setSearch({ step }, { replace: true });
        }}
      />
      <div {...body('content')}>
        {latest === undefined ? null : (
          <>
            <VersionPanel key={latest.number} lab={detail.id} version={latest} canEdit={canEdit} />
            <ExperimentsPanel key={`experiments-${String(latest.number)}`} lab={detail} version={latest} canEdit={canEdit} />
          </>
        )}
        <EarlierVersions versions={earlier} />
      </div>
      <div {...body('test')}>
        {latest !== undefined && canEdit ? (
          <TrialPanel
            key={latest.number}
            source={{ kind: 'lab', lab: detail.id, version: latest.number }}
            primary={next === 'test'}
          />
        ) : (
          <p className="text-sm text-muted">Only the lead of this lab can try it here.</p>
        )}
        <TrialHistory trials={detail.trials} />
      </div>
      <div {...body('publish')}>
        <Assignments assignments={detail.assignments} />
        {publishable === undefined ? (
          <Panel title="Publish to a batch">
            <p className="text-sm text-muted">
              The lead of this lab has not published it yet. You can publish it to your batch once they have.
            </p>
          </Panel>
        ) : (
          <PublishPanel key={`publish-${String(publishable.number)}`} lab={detail} version={publishable} />
        )}
        {latest !== undefined && canEdit && corrects ? (
          <CorrectionPanel key={`correction-${String(latest.number)}`} lab={detail.id} version={latest.number} />
        ) : null}
      </div>
      <div {...body('team')}>
        <TeamPanel lab={detail} canManage={canManage} />
      </div>
    </>
  );
}
