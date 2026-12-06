import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useRef, useState, type FormEvent } from 'react';
import { Link } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button, ButtonLink } from '../../ui/Button';
import { ConfirmButton } from '../../ui/Dialog';
import { Field, TextInput } from '../../ui/Field';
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
  type LibraryUploadReport,
  type LibraryUploadedLab,
} from './libraryApi';
import { libraryLabPath } from './libraryLabels';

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
    <div role="status" className="flex flex-col gap-3 rounded-box border border-line bg-side p-3">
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
    <div role="alert" className="flex flex-col gap-3 rounded-box border border-err bg-err-bg p-3 text-sm text-text">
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
        <p className="text-sm text-text">
          A bundle is a .zip of library labs, each with its details, starter notebook, solution and checks. Uploading a
          lab again with a higher version adds that version; versions already in the library stay as they are. Labs
          faculty have already copied are never changed. Every upload is recorded in the audit log.
        </p>
        <Field label="Bundle file (.zip)" hint="Choose a .zip bundle up to 100 MB, then select Upload bundle.">
          {(control) => (
            <TextInput
              {...control}
              type="file"
              accept=".zip,application/zip"
              disabled={upload.isPending}
              onChange={(event) => {
                setFile(event.target.files?.[0] ?? null);
                upload.reset();
              }}
            />
          )}
        </Field>
        <div>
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
      <div className="flex flex-col gap-3">
        <p className="text-sm text-text">
          Adds the dataset each lab declares to the dataset library, shared with everyone and kept with its licence, so
          notebooks find it at ~/datasets. Datasets already there are left as they are. Every dataset added is recorded
          in the audit log.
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

function LibraryLabs() {
  const library = useQuery(libraryQuery(noLibraryFilters));
  return (
    <Panel title="Labs in the library" flush>
      <div className="flex flex-col gap-3 p-4">
        <p className="text-sm text-muted">
          Hide a lab to take it out of the faculty library, for example while it is being fixed. Hiding never changes
          labs faculty have already copied.
        </p>
        <QueryStatus query={library} loading="Loading the lab library" failure="The lab library could not be loaded">
          {({ labs }) =>
            labs.length === 0 ? (
              <EmptyState
                title="No labs in the library yet"
                detail="Upload a bundle above. Its labs appear here and in the faculty library."
              />
            ) : (
              <Table
                caption="Labs in the library"
                rows={labs}
                rowKey={(lab) => lab.id}
                columns={[
                  {
                    header: 'Lab',
                    cell: (lab) => (
                      <Link to={libraryLabPath(lab.id)} className="font-semibold text-action">
                        {lab.title}
                        <span className="ml-2 font-mono font-normal text-muted">{lab.id}</span>
                      </Link>
                    ),
                  },
                  { header: 'Newest version', cell: (lab) => lab.version, numeric: true },
                  {
                    header: 'Status',
                    cell: (lab) => (lab.status === 'planned' ? <Pill tone="warn">Planned</Pill> : <Pill tone="ok">Ready</Pill>),
                  },
                  {
                    header: 'Faculty can see it',
                    cell: (lab) =>
                      lab.hidden ? <Pill tone="neutral">Hidden from faculty</Pill> : <Pill tone="ok">Visible</Pill>,
                  },
                  { header: 'Action', cell: (lab) => <VisibilityButton lab={lab} /> },
                ]}
              />
            )
          }
        </QueryStatus>
      </div>
    </Panel>
  );
}

function UploadHistory() {
  const uploads = useQuery(libraryUploadsQuery);
  return (
    <Panel title="Upload history" flush>
      <div className="p-4">
        <QueryStatus query={uploads} loading="Loading the upload history" failure="The upload history could not be loaded">
          {(list) =>
            list.length === 0 ? (
              <EmptyState
                title="No bundle has been uploaded yet"
                detail="Each upload appears here with who made it and how many labs it added."
              />
            ) : (
              <Table
                caption="Upload history"
                rows={list}
                rowKey={(upload) => upload.id}
                columns={[
                  { header: 'File', cell: (upload) => <span className="font-mono">{upload.file_name}</span> },
                  { header: 'Uploaded by', cell: (upload) => upload.uploaded_by ?? 'Not recorded' },
                  { header: 'When', cell: (upload) => formatMoment(upload.uploaded_at) },
                  { header: 'Added', cell: (upload) => upload.added, numeric: true },
                  { header: 'Already there', cell: (upload) => upload.unchanged, numeric: true },
                ]}
              />
            )
          }
        </QueryStatus>
      </div>
    </Panel>
  );
}

export default function LibraryAdminPage() {
  return (
    <div className="flex flex-col gap-4">
      <PageHead
        title="Manage lab library"
        subtitle="Upload ready-made labs for faculty to preview and copy. Faculty find them under Teaching, Lab library."
        actions={<ButtonLink to="/teaching/library">Open the faculty library</ButtonLink>}
      />
      <UploadPanel />
      <LibraryDatasets />
      <LibraryLabs />
      <UploadHistory />
    </div>
  );
}
