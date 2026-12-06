import { useQuery } from '@tanstack/react-query';
import { useCallback, useEffect, useRef, useState } from 'react';
import { useParams } from 'react-router';
import { StudioApiError } from '../../api/client';
import { NotebookPanels } from '../../shell/Panels';
import type { LabFile } from '../../shell/plugin';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button, ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { EmptyState, ErrorState, LoadingState } from '../../ui/states';
import { useToasts } from '../../ui/toasts';
import { AskModelPanel } from './AskModelPanel';
import {
  notebookQuery,
  stopWithNotebook,
  useStartNotebook,
  useStopNotebook,
  type NotebookPage as Notebook,
  type RestoredNotebookVersion,
} from './api';
import { byteSize, putFiles, readNotebook, saveAll, writeNotebook } from './jupyter';
import { SaveVersionDialog } from './SaveVersionDialog';
import { VersionsPanel } from './VersionsPanel';

const STARTING_SERVER = 'Starting your notebook. This takes up to a minute the first time.';
const PREPARING_BROWSER = 'Preparing your notebook. The first open downloads about 10 to 20 MB.';
const COULD_NOT_START = 'Your notebook could not start. Try again; if it keeps failing, tell your faculty.';
const COPY_EVERY_MS = 60_000;
const BEACON_LIMIT = 60_000;

export default function NotebookPage() {
  const { labId = '' } = useParams();
  const page = useQuery(notebookQuery(labId));
  return (
    <QueryStatus query={page} loading="Opening your lab" failure="Your lab could not be opened">
      {(notebook) => <Workspace lab={labId} notebook={notebook} />}
    </QueryStatus>
  );
}

interface WorkspaceProps {
  lab: string;
  notebook: Notebook;
}

function Workspace({ lab, notebook }: WorkspaceProps) {
  const start = useStartNotebook(lab);
  const stop = useStopNotebook(lab);
  const show = useToasts((state) => state.show);
  const frame = useRef<HTMLIFrameElement>(null);
  const [opened, setOpened] = useState(false);
  const [loaded, setLoaded] = useState(false);
  const [sawRunning, setSawRunning] = useState(false);
  const [savingVersion, setSavingVersion] = useState(false);
  const [frameKey, setFrameKey] = useState(0);
  const latest = useRef<string | null>(null);
  const onServer = notebook.runs_in === 'server';
  const file = notebook.notebook_file;

  if (notebook.server === 'running' && !sawRunning) {
    setSawRunning(true);
  }

  const ready = onServer ? notebook.server === 'running' : notebook.browser_ready;
  const showing = opened && ready;
  const stoppedByUs = stop.isSuccess && notebook.server === 'stopped';
  const stoppedIdle = onServer && sawRunning && notebook.server === 'stopped' && !stop.isSuccess;
  const versionReady = file !== null && (onServer ? showing : showing && loaded);

  const current = useCallback(async (): Promise<string | null> => {
    if (onServer || file === null) {
      return null;
    }
    const text = await readNotebook(frame.current, file, true);
    if (text !== null) {
      latest.current = text;
    }
    return text;
  }, [onServer, file]);

  const putBack = useCallback(async (restored: RestoredNotebookVersion) => {
    if (restored.notebook === null) {
      return;
    }
    const written = await writeNotebook(frame.current, restored.file_name, restored.notebook);
    if (!written) {
      throw new Error('the notebook is not open');
    }
    latest.current = restored.notebook;
    setLoaded(false);
    setFrameKey((key) => key + 1);
  }, []);

  const place = useCallback(
    (files: readonly LabFile[]) => putFiles(frame.current, files),
    [],
  );

  useEffect(() => {
    if (!showing || onServer || file === null) {
      return undefined;
    }
    const copy = window.setInterval(() => {
      readNotebook(frame.current, file, false).then(
        (text) => {
          if (text !== null) {
            latest.current = text;
          }
        },
        () => undefined,
      );
    }, COPY_EVERY_MS);
    return () => {
      window.clearInterval(copy);
    };
  }, [showing, onServer, file]);

  useEffect(() => {
    if (!showing || onServer) {
      return undefined;
    }
    const leave = () => {
      if (!('sendBeacon' in navigator)) {
        return;
      }
      const text = latest.current;
      const body = JSON.stringify({ notebook: text });
      if (text !== null && byteSize(body) <= BEACON_LIMIT) {
        navigator.sendBeacon(`/api/notebooks/labs/${lab}/stop`, new Blob([body], { type: 'application/json' }));
      } else {
        navigator.sendBeacon(`/api/notebooks/labs/${lab}/stop`);
      }
    };
    window.addEventListener('pagehide', leave);
    return () => {
      window.removeEventListener('pagehide', leave);
      if (latest.current === null) {
        leave();
      } else {
        stopWithNotebook(lab, latest.current).catch(leave);
      }
    };
  }, [showing, onServer, lab]);

  const open = () => {
    stop.reset();
    setLoaded(false);
    start.mutate(undefined, {
      onSuccess: () => {
        setOpened(true);
      },
    });
  };

  const save = () => {
    saveAll(frame.current).then(
      (saved) => {
        if (saved) {
          void current().catch(() => null);
        }
        show(
          saved ? 'Saved your notebook.' : 'Your notebook is still opening. Try Save again in a moment.',
          saved ? 'ok' : 'info',
        );
      },
      () => {
        show('Your notebook could not be saved. Use File, then Save, inside the notebook.', 'err');
      },
    );
  };

  if (!onServer && !notebook.browser_ready) {
    return (
      <div className="flex flex-col gap-4">
        <PageHead title={notebook.title} actions={<ButtonLink to="/labs">Back to labs</ButtonLink>} />
        <EmptyState
          title="Notebooks are not set up on this server yet"
          detail="Your lab files are safe. Tell your faculty; they can ask the AI Lab administrators to finish the setup."
          action={<ButtonLink to="/labs">Back to labs</ButtonLink>}
        />
      </div>
    );
  }

  return (
    <div className="flex flex-col gap-4">
      <PageHead
        title={notebook.title}
        subtitle={onServer ? 'Runs on a REVA server, so it is faster and supports PyTorch.' : 'Runs in your browser. Nothing to install.'}
        actions={
          <>
            {showing && onServer ? (
              <ButtonLink variant="primary" to={notebook.address} target="_blank" rel="noopener noreferrer">
                Open my notebook
              </ButtonLink>
            ) : null}
            {showing && !onServer ? (
              <Button variant="primary" onClick={save}>
                Save
              </Button>
            ) : null}
            {versionReady ? (
              <Button
                onClick={() => {
                  setSavingVersion(true);
                }}
              >
                Save version
              </Button>
            ) : null}
            {showing ? null : (
              <Button variant="primary" onClick={open} disabled={start.isPending}>
                Start
              </Button>
            )}
            {notebook.grading_assignment === null ? null : (
              <ButtonLink to={`/grading/assignments/${notebook.grading_assignment}`}>Submit my work</ButtonLink>
            )}
            {showing && onServer ? (
              <Button onClick={() => { stop.mutate(); }} disabled={stop.isPending}>
                Stop notebook
              </Button>
            ) : null}
            <ButtonLink to="/labs">Back to labs</ButtonLink>
          </>
        }
      />
      {!onServer && notebook.datasets_too_large ? (
        <p role="status" className="rounded-box bg-warn-bg px-3 py-2 text-sm text-warn">
          This lab&apos;s datasets are larger than a notebook in your browser can hold, so they are not in your datasets
          folder here. The lab needs a REVA server notebook; ask your faculty to switch it.
        </p>
      ) : null}
      {start.isPending ? <LoadingState label={onServer ? STARTING_SERVER : PREPARING_BROWSER} /> : null}
      {start.isError ? (
        <ErrorState
          title="Your notebook could not start"
          detail={start.error instanceof StudioApiError ? start.error.message : COULD_NOT_START}
          onRetry={open}
        />
      ) : null}
      {stop.isError ? (
        <ErrorState
          title="Your notebook could not be stopped"
          detail="It stops on its own after 30 minutes of no activity, and your work is saved."
        />
      ) : null}
      {opened && onServer && notebook.server === 'starting' ? <LoadingState label={STARTING_SERVER} /> : null}
      {stoppedIdle ? (
        <EmptyState
          title="Your notebook stopped after 30 minutes of no activity"
          detail="Your work is saved. Press Start to open it again."
        />
      ) : null}
      {stoppedByUs ? (
        <EmptyState title="Your notebook is stopped" detail="Your work is saved. Press Start to open it again." />
      ) : null}
      {showing && onServer ? (
        <p className="text-sm text-muted">
          Your notebook opens in a new tab. It saves there every two minutes, and whenever you press Ctrl+S.
        </p>
      ) : null}
      {showing && !onServer ? (
        <>
          {loaded ? null : <LoadingState label={PREPARING_BROWSER} />}
          <iframe
            key={frameKey}
            ref={frame}
            title={`Notebook for ${notebook.title}`}
            src={notebook.address}
            onLoad={() => {
              setLoaded(true);
            }}
            className="h-[75vh] w-full rounded-box border border-line bg-bg"
          />
        </>
      ) : null}
      {file === null ? null : (
        <VersionsPanel lab={lab} ready={versionReady} onServer={onServer} current={current} onRestored={putBack} />
      )}
      {savingVersion ? (
        <SaveVersionDialog
          lab={lab}
          current={current}
          needsCopy={!onServer}
          onClose={() => {
            setSavingVersion(false);
          }}
        />
      ) : null}
      {onServer ? null : <AskModelPanel />}
      <NotebookPanels lab={lab} onServer={onServer} current={current} place={place} />
    </div>
  );
}
