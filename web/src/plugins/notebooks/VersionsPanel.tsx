import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { StudioApiError } from '../../api/client';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button, ButtonLink } from '../../ui/Button';
import { Dialog } from '../../ui/Dialog';
import { Panel } from '../../ui/Panel';
import { EmptyState } from '../../ui/states';
import { useToasts } from '../../ui/toasts';
import { useRestoreVersion, versionsQuery, type NotebookVersion, type RestoredNotebookVersion } from './api';
import { byteSize } from './jupyter';
import { keepRule, kindText, noteText, savedAt, savedWhileWorking, tooLarge } from './versionLabels';

export class CannotPutBack extends Error {}

const STILL_OPENING = 'Your notebook is still opening. Try again in a moment.';

interface VersionsPanelProps {
  lab: string;
  ready: boolean;
  onServer: boolean;
  current: () => Promise<string | null>;
  onRestored: (restored: RestoredNotebookVersion) => Promise<void>;
}

export function compareLink(lab: string, picked: readonly NotebookVersion[]) {
  const [older, newer] = [...picked].sort((left, right) => left.saved_at.localeCompare(right.saved_at));
  if (older === undefined || newer === undefined) {
    return undefined;
  }
  return `/notebooks/${lab}/compare?older=${older.id}&newer=${newer.id}`;
}

export function VersionsPanel({ lab, ready, onServer, current, onRestored }: VersionsPanelProps) {
  const versions = useQuery(versionsQuery(lab));
  const [picked, setPicked] = useState<NotebookVersion[]>([]);
  const [restoring, setRestoring] = useState<NotebookVersion | undefined>(undefined);

  const toggle = (version: NotebookVersion) => {
    setPicked((now) =>
      now.some((chosen) => chosen.id === version.id)
        ? now.filter((chosen) => chosen.id !== version.id)
        : [...now, version].slice(-2),
    );
  };
  const comparing = compareLink(lab, picked);

  return (
    <Panel
      title="Versions"
      flush
      actions={
        comparing === undefined ? (
          <span className="text-xs text-muted">Pick two to compare</span>
        ) : (
          <ButtonLink to={comparing}>Compare the two picked</ButtonLink>
        )
      }
    >
      <QueryStatus query={versions} loading="Loading your versions" failure="Your versions could not be loaded">
        {(list) => (
          <div className="flex flex-col gap-2 px-6 pb-3">
            <p className="text-sm text-muted">
              {keepRule(list.keeps)}{' '}
              {ready ? null : 'Start your notebook to save or restore a version.'}
            </p>
            {list.versions.length === 0 ? (
              <EmptyState
                title="No versions yet"
                detail="Press Save version to keep a copy of your notebook you can come back to. The studio also keeps one when you submit and when your notebook stops."
              />
            ) : (
              <ul aria-label="Saved versions of your notebook, newest first" className="flex flex-col divide-y divide-line/70">
                {list.versions.map((version) => (
                  <li key={version.id} className="flex flex-wrap items-center gap-x-4 gap-y-3 py-4">
                    <input
                      type="checkbox"
                      aria-label={`Pick the version from ${savedAt(version)} to compare`}
                      checked={picked.some((chosen) => chosen.id === version.id)}
                      onChange={() => {
                        toggle(version);
                      }}
                    />
                    <div className="flex min-w-0 flex-1 basis-44 flex-col gap-0.5">
                      <span className="text-base font-medium text-ink tabular-nums">{savedAt(version)}</span>
                      {savedWhileWorking(version) ? null : (
                        <span className="text-sm break-words text-text">{noteText(version)}</span>
                      )}
                      <span className="text-sm text-muted">{kindText(version)}</span>
                    </div>
                    <div className="flex gap-2">
                      <ButtonLink variant="ghost" size="sm" to={`/notebooks/${lab}/versions/${version.id}`}>
                        Open <span className="sr-only">the version from {savedAt(version)}</span>
                      </ButtonLink>
                      <Button
                        size="sm"
                        disabled={!ready}
                        onClick={() => {
                          setRestoring(version);
                        }}
                      >
                        Restore <span className="sr-only">the version from {savedAt(version)}</span>
                      </Button>
                    </div>
                  </li>
                ))}
              </ul>
            )}
          </div>
        )}
      </QueryStatus>
      {restoring === undefined ? null : (
        <RestoreDialog
          lab={lab}
          version={restoring}
          onServer={onServer}
          current={current}
          onRestored={onRestored}
          onClose={() => {
            setRestoring(undefined);
          }}
        />
      )}
    </Panel>
  );
}

interface RestoreDialogProps {
  lab: string;
  version: NotebookVersion;
  onServer: boolean;
  current: () => Promise<string | null>;
  onRestored: (restored: RestoredNotebookVersion) => Promise<void>;
  onClose: () => void;
}

function restoredMessage(restored: RestoredNotebookVersion, onServer: boolean) {
  const kept =
    restored.saved_current === null
      ? 'Your notebook before the restore was already saved as a version.'
      : 'Your notebook before the restore is saved as a version.';
  const reopen = onServer ? ' If your notebook is open in another tab, close it and open it again.' : '';
  return `Restored the version from ${savedAt(restored.version)}. ${kept}${reopen}`;
}

function RestoreDialog({ lab, version, onServer, current, onRestored, onClose }: RestoreDialogProps) {
  const restore = useRestoreVersion(lab);
  const show = useToasts((state) => state.show);
  const [problem, setProblem] = useState<string | undefined>(undefined);
  const [working, setWorking] = useState(false);

  const fail = (message: string) => {
    setWorking(false);
    setProblem(message);
  };

  const confirm = () => {
    setProblem(undefined);
    setWorking(true);
    current().then(
      (notebook) => {
        if (!onServer && notebook === null) {
          fail(STILL_OPENING);
          return;
        }
        if (notebook !== null && byteSize(notebook) > 20 * 1024 * 1024) {
          fail(tooLarge);
          return;
        }
        restore.mutate(
          { version: version.id, notebook },
          {
            onSuccess: (restored) => {
              onRestored(restored).then(
                () => {
                  show(restoredMessage(restored, onServer), 'ok');
                  onClose();
                },
                (error: unknown) => {
                  fail(
                    error instanceof CannotPutBack
                      ? error.message
                      : 'The version could not be put into your notebook. Reload the page and try again.',
                  );
                },
              );
            },
            onError: (error) => {
              fail(error instanceof StudioApiError ? error.message : 'The version could not be restored. Try again.');
            },
          },
        );
      },
      () => {
        fail('Your notebook could not be read. Use File, then Save, inside the notebook, and try again.');
      },
    );
  };

  return (
    <Dialog title="Restore this version?" onClose={onClose}>
      <p className="text-sm text-text">
        {`Your notebook will be replaced by the version from ${savedAt(version)} (${noteText(version)}). We save your current notebook as a version first, so you can come back to it.`}
      </p>
      {problem === undefined ? null : (
        <p role="alert" className="text-sm font-medium text-err">
          {problem}
        </p>
      )}
      <div className="flex justify-end gap-2">
        <Button onClick={onClose}>Cancel</Button>
        <Button variant="primary" onClick={confirm} disabled={working || restore.isPending}>
          Restore this version
        </Button>
      </div>
    </Dialog>
  );
}
