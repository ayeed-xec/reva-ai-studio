import { useQuery } from '@tanstack/react-query';
import { useState, type ReactNode } from 'react';
import { useParams, useSearchParams } from 'react-router';
import { topicOf } from '../../shell/programme';
import { QueryStatus } from '../../shell/QueryStatus';
import { useRights } from '../../shell/useRights';
import { Button, ButtonLink } from '../../ui/Button';
import { Field, Select } from '../../ui/Field';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { Tabs } from '../../ui/Tabs';
import { EmptyState } from '../../ui/states';
import { formatMoment } from './labels';
import { AddDatasets } from './AddDatasets';
import {
  addLabDatasets,
  libraryLabQuery,
  libraryQuery,
  noLibraryFilters,
  type LibraryLabVersion,
  type LibraryManifest,
} from './libraryApi';
import { libraryComparePath, trackLabels, versionParam, yearLabel } from './libraryLabels';
import { CoverThumb } from './CoverThumb';
import { deviceOf } from './labFilters';
import { useLabCovers } from './useLabCovers';
import { NotebookPreview } from './NotebookPreview';
import { LibraryLabEditor } from './LibraryLabEditor';
import { LibraryLabHistory } from './LibraryLabHistory';
import { TrialPanel } from './TrialPanel';
import { UseLibraryLabForm } from './UseLibraryLabForm';

function Detail({ term, children }: { term: string; children: ReactNode }) {
  return (
    <div className="flex flex-col gap-0.5">
      <dt className="text-sm text-muted">{term}</dt>
      <dd className="text-sm text-text">{children}</dd>
    </div>
  );
}

function About({ manifest }: { manifest: LibraryManifest }) {
  return (
    <Panel title="About this lab">
      <dl className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
        <Detail term="Courses">{manifest.courses.length === 0 ? 'None listed' : manifest.courses.join(', ')}</Detail>
        <Detail term="Program">{manifest.program}</Detail>
        <Detail term="Year">{yearLabel(manifest.year)}</Detail>
        <Detail term="Runs on">{deviceOf(manifest.id) ?? trackLabels[manifest.track]}</Detail>
        <Detail term="Domain">{manifest.domain}</Detail>
        <Detail term="Modality">{manifest.modality}</Detail>
        <Detail term="Level">{manifest.level}</Detail>
        <Detail term="Time">{manifest.time}</Detail>
      </dl>
      {manifest.course_mapping === '' ? null : (
        <div className="mt-4">
          <Detail term="How it fits the courses">
            <span className="whitespace-pre-wrap">{manifest.course_mapping}</span>
          </Detail>
        </div>
      )}
    </Panel>
  );
}

function Task({ manifest }: { manifest: LibraryManifest }) {
  return (
    <Panel title="What students do">
      <div className="flex flex-col gap-6 text-base text-text">
        <section aria-label="Objective" className="flex flex-col gap-2">
          <h3 className="text-base font-medium text-ink">Objective</h3>
          <p className="whitespace-pre-wrap">{manifest.objective}</p>
        </section>
        <section aria-label="Steps" className="flex flex-col gap-2">
          <h3 className="text-base font-medium text-ink">Steps</h3>
          {manifest.steps.length === 0 ? (
            <p className="text-muted">No steps are listed.</p>
          ) : (
            <ol className="flex list-decimal flex-col gap-1.5 pl-5">
              {manifest.steps.map((step, index) => (
                <li key={String(index)}>{step}</li>
              ))}
            </ol>
          )}
        </section>
        <section aria-label="Expected output" className="flex flex-col gap-2">
          <h3 className="text-base font-medium text-ink">Expected output</h3>
          <p className="whitespace-pre-wrap">{manifest.expected_output}</p>
        </section>
      </div>
    </Panel>
  );
}

function Assessment({ manifest }: { manifest: LibraryManifest }) {
  const total = manifest.assessment.reduce((sum, criterion) => sum + criterion.points, 0);
  const rows = [
    ...manifest.assessment.map((criterion, index) => ({ key: String(index), ...criterion, total: false })),
    { key: 'total', criterion: 'Total', points: total, total: true },
  ];
  return (
    <Panel title="Assessment" flush>
      {manifest.assessment.length === 0 ? (
        <p className="px-6 pb-4 text-sm text-muted">No marking scheme is listed for this lab.</p>
      ) : (
        <Table
          caption="Assessment"
          rows={rows}
          rowKey={(row) => row.key}
          columns={[
            { header: 'Criterion', cell: (row) => (row.total ? <strong>{row.criterion}</strong> : row.criterion) },
            {
              header: 'Marks',
              numeric: true,
              cell: (row) => (row.total ? <strong>{row.points}</strong> : row.points),
            },
          ]}
        />
      )}
    </Panel>
  );
}

function Dataset({ lab }: { lab: LibraryLabVersion }) {
  const { dataset } = lab.manifest;
  const rights = useRights();
  return (
    <Panel title="Dataset">
      {dataset === null ? (
        <p className="text-sm text-muted">This lab does not use a shared dataset.</p>
      ) : (
        <div className="flex flex-col gap-4 text-sm text-text">
          <dl className="grid gap-3 sm:grid-cols-2">
            <Detail term="Name">{dataset.name}</Detail>
            <Detail term="Licence">{dataset.licence}</Detail>
            <Detail term="Source">
              <a href={dataset.source_url} target="_blank" rel="noreferrer" className="break-all text-action underline">
                {dataset.source_url}
              </a>
            </Detail>
          </dl>
          <p>
            Students do not need to download it. It is available read-only in notebooks at{' '}
            <code className="font-mono">{`~/datasets/${dataset.library_slug}/`}</code>.
          </p>
          {rights.everywhere('labs.manage_library') ? (
            <AddDatasets
              label="Add this lab's datasets"
              pending="Adding this lab's datasets"
              add={() => addLabDatasets(lab.id, lab.version)}
            />
          ) : null}
        </div>
      )}
    </Panel>
  );
}

function Contents({ lab }: { lab: LibraryLabVersion }) {
  return (
    <Panel title="What comes with this lab">
      <div className="flex flex-col gap-2 text-sm text-text">
        <ul className="list-disc pl-5">
          <li>{lab.starter === null ? 'The starter notebook is not ready yet' : 'A starter notebook for students'}</li>
          <li>{lab.has_solution ? 'Includes a solution notebook' : 'No solution notebook is included'}</li>
          <li>{lab.has_checks ? 'Includes hidden grading checks' : 'No grading checks are included'}</li>
        </ul>
        <p className="text-muted">
          Students never see the solution or the hidden checks, and this preview does not show them.
        </p>
      </div>
    </Panel>
  );
}

function Starter({ lab }: { lab: LibraryLabVersion }) {
  return (
    <Panel title="Starter notebook">
      {lab.starter === null ? (
        <p className="text-sm text-muted">
          This lab is planned, so its starter notebook is not in the library yet. It appears here once an administrator
          uploads the finished lab.
        </p>
      ) : (
        <div className="flex flex-col gap-3">
          <p className="text-sm text-muted">What students see when they open the lab. Read-only here.</p>
          <NotebookPreview notebook={lab.starter} />
        </div>
      )}
    </Panel>
  );
}

function VersionPicker({ lab }: { lab: LibraryLabVersion }) {
  const [, setSearch] = useSearchParams();
  if (lab.versions.length < 2) {
    return null;
  }
  const earlier = lab.versions.filter((version) => version < lab.version).at(-1);
  return (
    <div className="flex flex-col items-start gap-3">
      <div className="w-full">
        <Field label="Library version">
          {(control) => (
            <Select
              {...control}
              value={String(lab.version)}
              options={[...lab.versions].reverse().map((version) => ({
                value: String(version),
                label:
                  version === lab.latest_version ? `Version ${String(version)} (newest)` : `Version ${String(version)}`,
              }))}
              onChange={(event) => {
                setSearch({ version: event.target.value });
              }}
            />
          )}
        </Field>
      </div>
      {earlier === undefined ? null : (
        <ButtonLink to={libraryComparePath(lab.id, earlier, lab.version)}>
          {`What changed since version ${String(earlier)}`}
        </ButtonLink>
      )}
    </div>
  );
}

function Preview({ lab }: { lab: LibraryLabVersion }) {
  const { manifest } = lab;
  const rights = useRights();
  const [, setSearch] = useSearchParams();
  const cover = useLabCovers()(lab.id);
  const [editing, setEditing] = useState(false);
  const canEdit = rights.everywhere('labs.edit_library') && lab.version === lab.latest_version;
  const canTry = rights.everywhere('labs.edit_library') && manifest.status === 'ready';
  const openVersion = (version: number) => {
    setEditing(false);
    setSearch({ version: String(version) });
  };
  const details = (
    <div className="grid items-start gap-8 lg:grid-cols-[minmax(0,1fr)_21rem]">
      <aside className="flex min-w-0 flex-col gap-6 rounded-lg bg-bg p-6 shadow-cell lg:sticky lg:top-6 lg:order-last">
        <UseLibraryLabForm key={`${lab.id}-${String(lab.version)}`} lab={lab} />
        <VersionPicker lab={lab} />
      </aside>
      <div className="flex min-w-0 flex-col gap-6">
        <Task manifest={manifest} />
        {canTry ? (
          <TrialPanel
            key={`trial-${lab.id}-${String(lab.version)}`}
            source={{ kind: 'library', id: lab.id, version: lab.version }}
          />
        ) : null}
        <Assessment manifest={manifest} />
        <Dataset lab={lab} />
        <Contents lab={lab} />
        <About manifest={manifest} />
        <Starter lab={lab} />
      </div>
    </div>
  );
  return (
    <>
      <div className="flex flex-wrap items-center gap-x-6 gap-y-4">
        <div className="aspect-[16/10] w-36 shrink-0 overflow-hidden rounded-lg">
          <CoverThumb cover={cover} title={manifest.title} />
        </div>
        <div className="flex min-w-0 flex-1 basis-72 flex-col gap-3">
          <PageHead
            title={manifest.title}
            subtitle={topicOf(lab.id)?.topic ?? manifest.domain}
            actions={
              <>
                <ButtonLink to="/teaching/library">All library labs</ButtonLink>
                {canEdit && !editing ? (
                  <Button
                    onClick={() => {
                      setEditing(true);
                    }}
                  >
                    Edit
                  </Button>
                ) : null}
              </>
            }
          />
          <div className="flex flex-wrap items-center gap-x-4 gap-y-2 text-sm text-muted">
            <span>{lab.id}</span>
            <span>{deviceOf(lab.id) ?? trackLabels[manifest.track]}</span>
            <span>{manifest.level}</span>
            <span>{manifest.time}</span>
            <span>{`Version ${String(lab.version)}, added ${formatMoment(lab.uploaded_at)}`}</span>
            {manifest.status === 'planned' ? <Pill tone="warn">Planned</Pill> : null}
            {lab.hidden ? <Pill tone="neutral">Hidden from faculty</Pill> : null}
          </div>
          {lab.hidden ? (
            <p className="text-sm text-muted">Only administrators can see this lab until it is shown again.</p>
          ) : null}
        </div>
      </div>
      {editing ? (
        <LibraryLabEditor
          lab={lab}
          onClose={() => {
            setEditing(false);
          }}
          onSaved={openVersion}
        />
      ) : (
        <Tabs
          label="Library lab"
          tabs={[
            { id: 'lab', label: 'Lab', panel: details },
            ...(rights.everywhere('labs.browse_library')
              ? [{ id: 'history', label: 'History', panel: <LibraryLabHistory id={lab.id} onRestored={openVersion} /> }]
              : []),
          ]}
        />
      )}
    </>
  );
}

function LibraryVersion({ id, version }: { id: string; version: number }) {
  const lab = useQuery(libraryLabQuery(id, version));
  return (
    <QueryStatus query={lab} loading="Loading the library lab" failure="The library lab could not be loaded">
      {(detail) => <Preview lab={detail} />}
    </QueryStatus>
  );
}

function NewestVersion({ id }: { id: string }) {
  const library = useQuery(libraryQuery(noLibraryFilters));
  return (
    <QueryStatus query={library} loading="Loading the library lab" failure="The library lab could not be loaded">
      {({ labs }) => {
        const summary = labs.find((lab) => lab.id === id);
        return summary === undefined ? (
          <EmptyState
            title="This lab is not in the library"
            detail="It may have been hidden by an administrator, or the address is wrong. Pick a lab from the library instead."
            action={<ButtonLink to="/teaching/library">Back to the library</ButtonLink>}
          />
        ) : (
          <LibraryVersion id={id} version={summary.version} />
        );
      }}
    </QueryStatus>
  );
}

export default function LibraryLabPage() {
  const { libraryId = '' } = useParams();
  const [search] = useSearchParams();
  const version = versionParam(search.get('version'));
  return version === null ? <NewestVersion id={libraryId} /> : <LibraryVersion id={libraryId} version={version} />;
}
