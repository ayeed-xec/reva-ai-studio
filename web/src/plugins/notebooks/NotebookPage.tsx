import { useQuery } from '@tanstack/react-query';
import { useEffect, useRef, useState } from 'react';
import { useParams } from 'react-router';
import { StudioApiError } from '../../api/client';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button, ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { EmptyState, ErrorState, LoadingState } from '../../ui/states';
import { useToasts } from '../../ui/toasts';
import { AskModelPanel } from './AskModelPanel';
import { notebookQuery, useStartNotebook, useStopNotebook, type NotebookPage as Notebook } from './api';

const STARTING_SERVER = 'Starting your notebook. This takes up to a minute the first time.';
const PREPARING_BROWSER = 'Preparing your notebook. The first open downloads about 10 to 20 MB.';
const COULD_NOT_START = 'Your notebook could not start. Try again; if it keeps failing, tell your faculty.';

interface JupyterWindow {
  jupyterapp?: { commands: { execute: (command: string) => Promise<unknown> } };
}

async function saveAll(frame: HTMLIFrameElement | null): Promise<boolean> {
  const app = (frame?.contentWindow as JupyterWindow | null | undefined)?.jupyterapp;
  if (app === undefined) {
    return false;
  }
  await app.commands.execute('docmanager:save-all');
  return true;
}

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
  const onServer = notebook.runs_in === 'server';

  if (notebook.server === 'running' && !sawRunning) {
    setSawRunning(true);
  }

  const ready = onServer ? notebook.server === 'running' : notebook.browser_ready;
  const showing = opened && ready;
  const stoppedByUs = stop.isSuccess && notebook.server === 'stopped';
  const stoppedIdle = onServer && sawRunning && notebook.server === 'stopped' && !stop.isSuccess;

  useEffect(() => {
    if (!showing || onServer) {
      return undefined;
    }
    const leave = () => {
      if ('sendBeacon' in navigator) {
        navigator.sendBeacon(`/api/notebooks/labs/${lab}/stop`);
      }
    };
    window.addEventListener('pagehide', leave);
    return () => {
      window.removeEventListener('pagehide', leave);
      leave();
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
      {onServer ? null : <AskModelPanel />}
    </div>
  );
}
