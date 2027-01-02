import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useRef, useState, type FormEvent } from 'react';
import { Link } from 'react-router';
import { topicOf } from '../../shell/programme';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button, ButtonLink } from '../../ui/Button';
import { ConfirmButton } from '../../ui/Dialog';
import { Field } from '../../ui/Field';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { useToasts } from '../../ui/toasts';
import { AddDatasets } from './AddDatasets';
import { formatMoment } from './labels';
import {
  addLibraryDatasets,
  BundleRefused,
  libraryQuery,
  libraryUploadsQuery,
  noLibraryFilters,
  setLibraryLabHidden,
  uploadBundle,
  type LibraryBundleProblem,
  type LibraryLabSummary,
  type LibraryUpload,
  type LibraryUploadReport,
  type LibraryUploadedLab,
} from './libraryApi';
import { FileInput } from './FileInput';
import { LabFilter, SearchInput } from './LabFilter';
import { deviceOf, matchesLab, searchFrom, type SubjectChoice } from './labFilters';
import { LabRow, LabRows } from './LabRow';
import { libraryLabPath, trackLabels } from './libraryLabels';
import { useLabCovers } from './useLabCovers';

function useLibraryChanged() {
  const queryClient = useQueryClient();
  return () => queryClient.invalidateQueries({ queryKey: ['labs', 'library'] });
}

function UploadedLabs({ title, labs, empty }: { title: string; labs: readonly LibraryUploadedLab[]; empty: string }) {
  return (
    <section aria-label={title} className="flex flex-col gap-1">
      <h3 className="text-sm font-semibold text-ink">{`${title} (${String(labs.length)})`}</h3>
      {labs.length === 0 ? (
        <p className="text-sm text-muted">{empty}</p>
      ) : (
        <ul className="flex flex-col gap-1 text-sm text-text">
          {labs.map((lab) => (
            <li key={`${lab.id}-${String(lab.version)}`} className="flex flex-wrap items-center gap-2">
              <Link to={libraryLabPath(lab.id, lab.version)} className="font-semibold text-action">
                {lab.title}
              </Link>
              <span className="font-mono text-muted">{`${lab.id}, version ${String(lab.version)}`}</span>
              {lab.status === 'planned' ? <Pill tone="warn">Planned</Pill> : null}
            </li>
          ))}
        </ul>
      )}
    </section>
  );
}

function UploadResult({ report }: { report: LibraryUploadReport }) {
  return (
    <div role="status" className="flex flex-col gap-3 rounded-box bg-side p-5">
      <p className="text-sm font-medium text-ok">
        {`${report.file_name} was uploaded. ${String(report.added.length)} added, ${String(report.unchanged.length)} already in the library.`}
      </p>
      <UploadedLabs title="Added" labs={report.added} empty="Nothing new was added." />
      <UploadedLabs
        title="Already in the library"
        labs={report.unchanged}
        empty="Every lab in this bundle was new or a higher version."
      />
    </div>
  );
}

function groupedProblems(problems: readonly LibraryBundleProblem[]) {
  const groups = new Map<string | null, string[]>();
  for (const problem of problems) {
    groups.set(problem.lab, [...(groups.get(problem.lab) ?? []), problem.message]);
  }
  return [...groups.entries()].sort(([a], [b]) => (a === null ? -1 : b === null ? 1 : a.localeCompare(b)));
}

function UploadFailure({ error }: { error: Error }) {
  if (!(error instanceof BundleRefused)) {
    return (
      <p role="alert" className="text-sm font-medium text-err">
        {error.message}
      </p>
    );
  }
  return (
    <div role="alert" className="flex flex-col gap-3 rounded-box bg-err-bg p-5 text-sm text-text">
      <p className="font-medium text-err">{error.message}</p>
      <p>Nothing was added. Fix these problems in the bundle, then upload it again.</p>
      {groupedProblems(error.problems).map(([lab, messages]) => (
        <section key={lab ?? ''} aria-label={lab === null ? 'Whole bundle' : `Lab ${lab}`} className="flex flex-col gap-1">
          <h3 className="font-semibold text-ink">{lab === null ? 'Whole bundle' : `Lab ${lab}`}</h3>
          <ul className="list-disc pl-5">
            {messages.map((message, index) => (
              <li key={String(index)}>{message}</li>
            ))}
          </ul>
        </section>
      ))}
    </div>
  );
}

function UploadPanel() {
  const changed = useLibraryChanged();
  const form = useRef<HTMLFormElement>(null);
  const [file, setFile] = useState<File | null>(null);
  const upload = useMutation({
    mutationFn: uploadBundle,
    onSuccess: async () => {
      form.current?.reset();
      setFile(null);
      await changed();
    },
  });

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (file !== null) {
      upload.mutate(file);
    }
  }

  return (
    <Panel title="Upload a bundle">
      <form ref={form} aria-label="Upload a bundle" onSubmit={submit} className="flex flex-col gap-3">
        <p className="text-sm text-muted">
          A higher version of a lab is added beside the earlier ones. Labs faculty have already copied never change.
          Every upload is recorded in the audit log.
        </p>
        <Field label="Bundle file (.zip)" hint="Labs with their details, starter notebook, solution and checks, up to 100 MB.">
          {(control) => (
            <FileInput
              {...control}
              accept=".zip,application/zip"
              disabled={upload.isPending}
              onChange={(event) => {
                setFile(event.target.files?.[0] ?? null);
                upload.reset();
              }}
            />
          )}
        </Field>
        <div className="flex justify-end">
          <Button type="submit" variant="primary" disabled={file === null || upload.isPending}>
            {upload.isPending ? 'Uploading the bundle' : 'Upload bundle'}
          </Button>
        </div>
        {upload.error === null ? null : <UploadFailure error={upload.error} />}
        {upload.data === undefined ? null : <UploadResult report={upload.data} />}
      </form>
    </Panel>
  );
}

function LibraryDatasets() {
  return (
    <Panel title="Datasets the labs read">
      <div className="flex flex-col gap-4">
        <p className="text-sm text-muted">
          Adds the dataset each lab declares to the dataset library, shared with everyone and kept with its licence.
          Datasets already there stay as they are. Every dataset added is recorded in the audit log.
        </p>
        <AddDatasets label="Add every lab's datasets" pending="Adding the labs' datasets" add={addLibraryDatasets} />
      </div>
    </Panel>
  );
}

function VisibilityButton({ lab }: { lab: LibraryLabSummary }) {
  const changed = useLibraryChanged();
  const show = useToasts((state) => state.show);
  const toggle = useMutation({
    mutationFn: () => setLibraryLabHidden(lab.id, !lab.hidden),
    onSuccess: async () => {
      show(
        lab.hidden
          ? `${lab.title} is shown to faculty again.`
          : `${lab.title} is hidden from faculty. Labs they already copied keep working.`,
        'ok',
      );
      await changed();
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });
  if (lab.hidden) {
    return (
      <Button
        disabled={toggle.isPending}
        aria-label={`Show ${lab.title} to faculty`}
        onClick={() => {
          toggle.mutate();
        }}
      >
        Show
      </Button>
    );
  }
  return (
    <ConfirmButton
      disabled={toggle.isPending}
      aria-label={`Hide ${lab.title} from faculty`}
      title={`Hide ${lab.title} from faculty?`}
      detail="Faculty can no longer find it in the library or copy it. Labs they already copied keep working, and you can show it again at any time."
      confirm="Hide"
      onConfirm={() => {
        toggle.mutate();
      }}
    >
      Hide
    </ConfirmButton>
  );
}

function LabChooser({ labs }: { labs: readonly LibraryLabSummary[] }) {
  const coverOf = useLabCovers();
  const [search, setSearch] = useState('');
  const [subject, setSubject] = useState<SubjectChoice>('all');
  const shown = labs.filter((lab) => matchesLab(lab.id, lab.title, search, subject));
  return (
    <>
      {labs.length < searchFrom ? null : (
        <LabFilter
          codes={labs.map((lab) => lab.id)}
          subject={subject}
          onSubject={setSubject}
          search={<SearchInput label="Search the library" value={search} onChange={setSearch} />}
        />
      )}
      {shown.length === 0 ? (
        <EmptyState title="No lab matches" detail="Try one word from the title, or choose another subject." />
      ) : (
        <LabRows label="Labs in the library">
          {shown.map((lab) => (
            <LabRow
              key={lab.id}
              cover={coverOf(lab.id)}
              title={lab.title}
              to={libraryLabPath(lab.id)}
              topic={topicOf(lab.id)?.topic ?? lab.domain}
              facts={[lab.id, deviceOf(lab.id) ?? trackLabels[lab.track], `Version ${String(lab.version)}`]}
            >
              <div className="flex flex-wrap items-center gap-2 sm:justify-end">
                {lab.status === 'planned' ? <Pill tone="warn">Planned</Pill> : null}
                {lab.hidden ? <Pill tone="neutral">Hidden from faculty</Pill> : null}
                <VisibilityButton lab={lab} />
              </div>
            </LabRow>
          ))}
        </LabRows>
      )}
    </>
  );
}

function LibraryLabs() {
  const library = useQuery(libraryQuery(noLibraryFilters));
  return (
    <section aria-label="Labs" className="flex flex-col gap-4">
      <div className="flex flex-col gap-1">
        <h2 className="text-lg font-medium tracking-tight text-ink">Labs in the library</h2>
        <p className="text-sm text-muted">Hide a lab to take it out of the faculty library. Copies faculty already made keep working.</p>
      </div>
      <QueryStatus query={library} loading="Loading the lab library" failure="The lab library could not be loaded">
        {({ labs }) =>
          labs.length === 0 ? (
            <EmptyState
              title="No labs in the library yet"
              detail="Upload a bundle above. Its labs appear here and in the faculty library."
            />
          ) : (
            <LabChooser labs={labs} />
          )
        }
      </QueryStatus>
    </section>
  );
}

const uploadsShown = 3;

function UploadTable({ caption, uploads }: { caption: string; uploads: readonly LibraryUpload[] }) {
  return (
    <Table
      caption={caption}
      rows={uploads}
      rowKey={(upload) => upload.id}
      columns={[
        {
          header: 'File',
          cell: (upload) => (
            <div className="flex flex-col gap-0.5">
              <span className="font-medium break-words text-ink">{upload.file_name}</span>
              <span className="text-muted">{upload.uploaded_by ?? 'Not recorded'}</span>
            </div>
          ),
        },
        { header: 'When', cell: (upload) => formatMoment(upload.uploaded_at) },
        {
          header: 'Labs',
          cell: (upload) => (
            <div className="flex flex-col gap-0.5">
              <span>{`${String(upload.added)} added`}</span>
              <span className="text-muted">{`${String(upload.unchanged)} already there`}</span>
            </div>
          ),
        },
      ]}
    />
  );
}

function UploadHistory() {
  const uploads = useQuery(libraryUploadsQuery);
  return (
    <Panel title="Upload history" flush>
      <QueryStatus query={uploads} loading="Loading the upload history" failure="The upload history could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <p className="px-6 pb-4 text-sm text-muted">No bundle has been uploaded yet.</p>
          ) : (
            <>
              <UploadTable caption="Upload history" uploads={list.slice(0, uploadsShown)} />
              {list.length <= uploadsShown ? null : (
                <details>
                  <summary className="cursor-pointer px-6 py-3 text-sm font-medium text-ink">
                    {`Earlier uploads (${String(list.length - uploadsShown)})`}
                  </summary>
                  <UploadTable caption="Earlier uploads" uploads={list.slice(uploadsShown)} />
                </details>
              )}
            </>
          )
        }
      </QueryStatus>
    </Panel>
  );
}

export default function LibraryAdminPage() {
  return (
    <>
      <PageHead
        title="Manage lab library"
        subtitle="Ready-made labs for faculty to preview and copy."
        actions={<ButtonLink to="/teaching/library">Open the faculty library</ButtonLink>}
      />
      <div className="grid items-start gap-6 lg:grid-cols-[minmax(0,3fr)_minmax(0,2fr)]">
        <UploadPanel />
        <LibraryDatasets />
      </div>
      <UploadHistory />
      <LibraryLabs />
    </>
  );
}
