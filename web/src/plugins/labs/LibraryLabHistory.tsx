import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { Pill } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { useToasts } from '../../ui/toasts';
import { formatMoment } from './labels';
import {
  libraryHistoryQuery,
  restoreLibraryLab,
  type LibraryFileChange,
  type LibraryLabEvent,
  type LibraryLabHistory as History,
} from './libraryApi';

const fileLabels: Record<LibraryFileChange['name'], string> = {
  'starter.ipynb': 'Starter notebook',
  'solution.ipynb': 'Solution notebook',
  'checks.py': 'Hidden grading checks',
};

const fileChangeLabels: Record<LibraryFileChange['change'], string> = {
  added: 'Added',
  removed: 'Removed',
  changed: 'Changed',
};

const lineMarks = { same: ' ', added: '+', removed: '-' } as const;
const lineTones = {
  same: '',
  added: 'bg-ok-bg text-ok',
  removed: 'bg-err-bg text-err',
} as const;

function headline(event: LibraryLabEvent) {
  const version = `Version ${String(event.version ?? '')}`;
  switch (event.kind) {
    case 'upload':
      return event.file_name === null ? `${version} uploaded` : `${version} uploaded in ${event.file_name}`;
    case 'edit':
      return `${version} saved from an edit`;
    case 'restore':
      return `${version} restored from version ${String(event.restored_from ?? '')}`;
    case 'hidden':
      return 'Hidden from faculty';
    case 'shown':
      return 'Shown to faculty again';
    case 'trial':
      return `${version} tried, as a trial that never counts as a grade`;
  }
}

function who(event: LibraryLabEvent) {
  if (event.by === null) {
    return 'Someone no longer in the studio';
  }
  return event.by.roles.length === 0 ? event.by.name : `${event.by.name} (${event.by.roles.join(', ')})`;
}

function Diff({ file }: { file: LibraryFileChange }) {
  if (file.diff === null) {
    return null;
  }
  return (
    <pre
      aria-label={`${fileLabels[file.name]} changes`}
      className="overflow-x-auto rounded-box bg-side p-4 font-mono text-xs"
    >
      {file.diff.map((line, index) =>
        line.kind === 'skipped' ? (
          <div key={String(index)} className="text-muted">{`… ${line.text} unchanged lines`}</div>
        ) : (
          <div key={String(index)} className={lineTones[line.kind]}>{`${lineMarks[line.kind]} ${line.text}`}</div>
        ),
      )}
    </pre>
  );
}

function Files({ files }: { files: readonly LibraryFileChange[] }) {
  if (files.length === 0) {
    return null;
  }
  return (
    <ul aria-label="Files" className="flex flex-col gap-2 text-sm text-text">
      {files.map((file) => (
        <li key={file.name} className="flex flex-col gap-1">
          <div className="flex items-center gap-2">
            <span>{fileLabels[file.name]}</span>
            <Pill tone="info">{fileChangeLabels[file.change]}</Pill>
            {file.name === 'starter.ipynb' ? null : (
              <span className="text-xs text-muted">Its contents are never shown here.</span>
            )}
          </div>
          <Diff file={file} />
        </li>
      ))}
    </ul>
  );
}

function Event({
  event,
  restore,
}: {
  event: LibraryLabEvent;
  restore: { label: string; pending: boolean; onClick: () => void } | null;
}) {
  return (
    <li className="flex flex-col gap-3 border-b border-line py-4 last:border-b-0">
      <div className="flex flex-wrap items-start justify-between gap-2">
        <div className="flex flex-col gap-0.5">
          <h3 className="text-base font-medium text-ink">{headline(event)}</h3>
          <p className="flex flex-wrap gap-x-4 text-sm text-muted">
            <span>{who(event)}</span>
            <span>{formatMoment(event.at)}</span>
          </p>
        </div>
        {restore === null ? null : (
          <Button disabled={restore.pending} onClick={restore.onClick}>
            {restore.label}
          </Button>
        )}
      </div>
      {event.changes.length === 0 ? null : (
        <Table
          caption={`Lab details changed in ${headline(event)}`}
          rows={event.changes}
          rowKey={(change) => change.field}
          columns={[
            {
              header: 'Detail',
              cell: (change) => <span className="font-semibold">{change.field}</span>,
            },
            {
              header: 'Before',
              cell: (change) => <span className="whitespace-pre-wrap">{change.before}</span>,
            },
            {
              header: 'After',
              cell: (change) => <span className="whitespace-pre-wrap">{change.after}</span>,
            },
          ]}
        />
      )}
      <Files files={event.files} />
    </li>
  );
}

function Events({ history, onRestored }: { history: History; onRestored: (version: number) => void }) {
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const restore = useMutation({
    mutationFn: (version: number) => restoreLibraryLab(history.id, version),
    onSuccess: async (saved, version) => {
      show(`Version ${String(version)} is restored as version ${String(saved.version)}.`, 'ok');
      await queryClient.invalidateQueries({ queryKey: ['labs', 'library'] });
      onRestored(saved.version);
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });
  const newest = Math.max(0, ...history.events.map((event) => event.version ?? 0));
  if (history.events.length === 0) {
    return <p className="text-sm text-muted">No changes are recorded for this lab yet.</p>;
  }
  return (
    <ol aria-label="Changes" className="flex flex-col">
      {history.events.map((event, index) => {
        const { version } = event;
        return (
          <Event
            key={String(index)}
            event={event}
            restore={
              history.can_edit && version !== null && version !== newest
                ? {
                    label: `Restore version ${String(version)}`,
                    pending: restore.isPending,
                    onClick: () => {
                      restore.mutate(version);
                    },
                  }
                : null
            }
          />
        );
      })}
    </ol>
  );
}

export function LibraryLabHistory({ id, onRestored }: { id: string; onRestored: (version: number) => void }) {
  const history = useQuery(libraryHistoryQuery(id));
  return (
    <QueryStatus query={history} loading="Loading the history" failure="The history could not be loaded">
      {(answer) => <Events history={answer} onRestored={onRestored} />}
    </QueryStatus>
  );
}
