import { useQuery } from '@tanstack/react-query';
import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import { useParams, useSearchParams } from 'react-router';
import { StudioApiError } from '../../api/client';
import { NotebookPanels } from '../../shell/Panels';
import type { LabFile } from '../../shell/plugin';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button, ButtonLink, buttonClass, Spinner } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { EmptyState, ErrorState, LoadingState, Skeleton } from '../../ui/states';
import { Tabs } from '../../ui/Tabs';
import { useToasts } from '../../ui/toasts';
import { AskModelHelp } from './AskModelPanel';
import { AskPanel, useAsk } from './AskPanel';
import {
  isAskRequest,
  isSubmittable,
  notebookQuery,
  stopWithNotebook,
  useStartNotebook,
  useStopNotebook,
  useSubmitSavedNotebook,
  type MachineChoice,
  type NotebookPage as Notebook,
  type RestoredNotebookVersion,
} from './api';
import { DatasetsPanel } from './DatasetsPanel';
import {
  activeCellSource,
  byteSize,
  cellCount,
  insertSuggestedCell,
  kernelStatus,
  putFiles,
  readNotebook,
  saveAll,
  toPython,
  writeNotebook,
} from './jupyter';
import { LabPanel } from './LabPanel';
import { NotebookAiPanel } from './NotebookAiPanel';
import { MachineDialog, machineName, minutesLine, remember, startingMachine } from './MachineDialog';
import { CommandBar, ContentsPanel, ShortcutsDialog, useSaveWatch } from './NotebookToolbar';
import { SaveVersionDialog } from './SaveVersionDialog';
import { MentorMessages } from './MentorMessages';
import { Sections, SeatPanel } from './SeatPanel';
import { SolutionButton } from './SolutionButton';
import { VersionsPanel } from './VersionsPanel';

const STARTING_SERVER = 'Starting your notebook. This takes up to a minute the first time.';
const PREPARING_BROWSER = 'Preparing your notebook. The first open downloads about 10 to 20 MB.';
const STARTING_PYTHON = 'Starting Python in your browser…';
const KERNEL_WATCH_MS = 500;
const KERNEL_PATIENCE_MS = 90_000;
const READY = new Set(['idle', 'busy']);
const COULD_NOT_START = 'Your notebook could not start. Try again; if it keeps failing, tell your faculty.';
const COPY_EVERY_MS = 60_000;
const AUTOSAVE_EVERY_MS = 60_000;
const BEACON_LIMIT = 60_000;

function Drawer({ label, title, wide = false, children }: { label: string; title: string; wide?: boolean; children: ReactNode }) {
  return (
    <details className="relative">
      <summary
        aria-label={title}
        className={`cursor-pointer list-none [&::-webkit-details-marker]:hidden ${buttonClass()}`}
      >
        {label}
      </summary>
      <div
        className={`absolute right-0 z-20 mt-1 flex max-h-[70vh] flex-col gap-3 overflow-y-auto rounded-lg border border-line bg-bg p-3 shadow-pop motion-safe:animate-pop-in ${wide ? 'w-[min(40rem,90vw)]' : 'w-[min(24rem,90vw)]'}`}
      >
        {children}
      </div>
    </details>
  );
}

function NotebookLoading({ label }: { label: string }) {
  return (
    <div role="status" className="absolute inset-0 flex flex-col gap-4 bg-bg p-6 font-sans">
      <div className="flex items-center gap-2 text-sm text-muted">
        <Spinner className="size-4 text-action" />
        {label}
      </div>
      <div aria-hidden="true" className="flex flex-col gap-3">
        {['w-11/12', 'w-3/4', 'w-5/6'].map((width) => (
          <div key={width} className="flex gap-3">
            <Skeleton className="h-4 w-10 shrink-0" />
            <div className="flex flex-1 flex-col gap-2 rounded-box border border-line p-3">
              <Skeleton className={`h-3 ${width}`} />
              <Skeleton className="h-3 w-1/2" />
            </div>
          </div>
        ))}
      </div>
    </div>
  );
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
  const [savingVersion, setSavingVersion] = useState(false);
  const [frameKey, setFrameKey] = useState(0);
  const [kernel, setKernel] = useState<string | null>(null);
  const [waitedLong, setWaitedLong] = useState(false);
  const [machine, setMachine] = useState<MachineChoice>(() => startingMachine(lab, notebook.runtime));
  const [choosingMachine, setChoosingMachine] = useState(false);
  const [showingShortcuts, setShowingShortcuts] = useState(false);
  const [panelOpen, setPanelOpen] = useState(true);
  const sections = notebook.sections ?? [];
  const [tab, setTab] = useState(sections.length > 0 ? 'ask' : 'lab');
  const { reply, ask } = useAsk(notebook.title);
  const [searchParams] = useSearchParams();
  const [picked, setPicked] = useState<string | null>(null);
  const experiment =
    sections.length > 0 ? (picked ?? sections[0]?.experiment ?? null) : searchParams.get('experiment');
  const lastError =
    reply === null ? null : [reply.request.error.ename, reply.request.error.evalue].filter((part) => part !== '').join(': ');
  const latest = useRef<string | null>(null);
  const onServer = notebook.runs_in === 'server';
  const file = notebook.notebook_file;
  const offer = notebook.runtime;
  const submitSaved = useSubmitSavedNotebook(notebook.grading_assignment);
  const pythonReady = kernel !== null && READY.has(kernel);
  const machineLabel = machineName(offer, machine);

  if (notebook.server === 'running' && !sawRunning) {
    setSawRunning(true);
  }

  const ready = onServer ? notebook.server === 'running' : notebook.browser_ready;
  const showing = opened && ready;
  const stoppedByUs = stop.isSuccess && notebook.server === 'stopped';
  const stoppedIdle = onServer && sawRunning && notebook.server === 'stopped' && !stop.isSuccess;
  const versionReady = file !== null && (onServer ? showing : showing && loaded);
  const saved = useSaveWatch(frame, showing && !onServer && loaded);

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
    if (!showing || onServer || !loaded) {
      return undefined;
    }
    const autosave = window.setInterval(() => {
      saveAll(frame.current).catch(() => false);
    }, AUTOSAVE_EVERY_MS);
    return () => {
      window.clearInterval(autosave);
    };
  }, [showing, onServer, loaded]);

  const starter = notebook.starter_notebook ?? null;
  const seeded = useRef(false);
  useEffect(() => {
    if (!showing || onServer || !loaded || file === null || starter === null || seeded.current) {
      return;
    }
    seeded.current = true;
    readNotebook(frame.current, file, false).then(
      (text) => {
        if (text === null || text.includes('"studio"')) {
          return;
        }
        void writeNotebook(frame.current, file, JSON.stringify(starter)).then((written) => {
          if (written) {
            setLoaded(false);
            setFrameKey((key) => key + 1);
          }
        });
      },
      () => undefined,
    );
  }, [showing, onServer, loaded, file, starter]);

  useEffect(() => {
    if (!showing || onServer || !loaded) {
      return undefined;
    }
    const watch = window.setInterval(() => {
      setKernel(kernelStatus(frame.current));
    }, KERNEL_WATCH_MS);
    const patience = window.setTimeout(() => {
      setWaitedLong(true);
    }, KERNEL_PATIENCE_MS);
    return () => {
      window.clearInterval(watch);
      window.clearTimeout(patience);
    };
  }, [showing, onServer, loaded]);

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

  useEffect(() => {
    const heard = (event: MessageEvent) => {
      if (
        event.origin !== window.location.origin ||
        event.source !== frame.current?.contentWindow ||
        !isAskRequest(event.data)
      ) {
        return;
      }
      const { mode, source, error } = event.data;
      ask({ mode, source, error });
      setTab('ask');
      setPanelOpen(true);
    };
    window.addEventListener('message', heard);
    return () => {
      window.removeEventListener('message', heard);
    };
  }, [ask]);

  const open = (choice: MachineChoice = machine) => {
    stop.reset();
    setLoaded(false);
    setKernel(null);
    setWaitedLong(false);
    start.mutate(offer.lab_allows === 'either' ? choice : undefined, {
      onSuccess: () => {
        setOpened(true);
      },
    });
  };

  const autoStart = !onServer && notebook.browser_ready && offer.lab_allows === 'browser';
  const tried = useRef(false);
  useEffect(() => {
    if (autoStart && !tried.current) {
      tried.current = true;
      open();
    }
  });

  const choose = (choice: MachineChoice) => {
    setChoosingMachine(false);
    setMachine(choice);
    remember(lab, choice);
    if (showing && offer.lab_allows === 'either') {
      open(choice);
    }
  };

  const download = (as: 'ipynb' | 'py') => {
    current().then(
      (text) => {
        if (text === null || file === null) {
          show('Your notebook is still opening. Try again in a moment.', 'info');
          return;
        }
        const body = as === 'py' ? toPython(text) : text;
        const link = document.createElement('a');
        link.href = URL.createObjectURL(new Blob([body], { type: as === 'py' ? 'text/x-python' : 'application/json' }));
        link.download = as === 'py' ? file.replace(/\.ipynb$/, '.py') : file;
        link.click();
        URL.revokeObjectURL(link.href);
      },
      () => {
        show('Your notebook could not be saved, so nothing was downloaded. Try again.', 'err');
      },
    );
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

  const submitWork = () => {
    current().then(
      (text) => {
        if (text === null) {
          show('Your notebook is still opening. Try Submit my work again in a moment.', 'info');
          return;
        }
        const parsed: unknown = JSON.parse(text);
        if (!isSubmittable(parsed)) {
          show('Your notebook could not be read. Use Upload a file instead.', 'err');
          return;
        }
        submitSaved.mutate(parsed, {
          onSuccess: () => {
            show(`Submitted your saved notebook for ${notebook.title}. It is being graded now.`, 'ok');
          },
          onError: (error) => {
            show(error.message, 'err');
          },
        });
      },
      () => {
        show('Your notebook could not be saved, so nothing was submitted. Try again.', 'err');
      },
    );
  };

  const statusLine = onServer
    ? `${machineLabel}. Your notebook ${notebook.server === 'running' ? 'is running' : 'is starting'}.`
    : `${machineName(offer, { kind: 'browser', gpu_gb: null })}. Python ${pythonReady ? `is ${kernel === 'busy' ? 'busy' : 'ready'}` : 'is starting'}.`;
  const labPanel = (
    <LabPanel objective={notebook.objective} steps={notebook.steps} assignment={notebook.grading_assignment} />
  );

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
            {versionReady ? (
              <Button
                onClick={() => {
                  setSavingVersion(true);
                }}
              >
                Save version
              </Button>
            ) : null}
            {notebook.grading_assignment !== null && showing && !onServer && loaded ? (
              <Button variant="primary" onClick={submitWork} disabled={submitSaved.isPending}>
                {submitSaved.isPending ? 'Submitting' : 'Submit my work'}
              </Button>
            ) : null}
            {notebook.grading_assignment === null ? null : (
              <ButtonLink
                to={`/grading/assignments/${notebook.grading_assignment}`}
              >
                {showing && !onServer && loaded ? 'Upload a file instead' : 'Submit my work'}
              </ButtonLink>
            )}
            {showing && onServer ? (
              <Button onClick={() => { stop.mutate(); }} disabled={stop.isPending}>
                Stop notebook
              </Button>
            ) : null}
            <ButtonLink variant="ghost" to="/labs">
              Back to labs
            </ButtonLink>
          </>
        }
      />
      <MentorMessages lab={lab} />
      {notebook.gpu_follows_turns === true ? <SeatPanel lab={lab} /> : null}
      {!onServer && notebook.datasets_too_large ? (
        <p role="status" className="rounded-box bg-warn-bg px-3 py-2 text-sm text-warn">
          This lab&apos;s datasets are larger than a notebook in your browser can hold, so they are not in your datasets
          folder here. The lab needs a REVA server notebook; ask your faculty to switch it.
        </p>
      ) : null}
      <section aria-label="Notebook" className="rounded-box border border-line bg-bg shadow-card">
        <header className="flex flex-wrap items-center justify-between gap-3 border-b border-line px-3 py-2">
          <p role="status" className="flex min-w-0 items-center gap-2 text-sm text-text">
            <span
              aria-hidden="true"
              className={`inline-block size-2 shrink-0 rounded-pill ${
                showing && (onServer || pythonReady) ? 'bg-ok' : showing ? 'bg-warn' : 'bg-line-strong'
              }`}
            />
            <span className="truncate">
              {showing ? statusLine : autoStart ? `Opening on ${machineLabel}…` : `Runs on ${machineLabel}. Press Start to open it.`}
            </span>
            {showing && !onServer && loaded ? <span className="text-muted">· {saved}</span> : null}
          </p>
          <span className="flex flex-wrap items-center gap-2">
            <Button
              onClick={() => {
                setChoosingMachine(true);
              }}
              aria-haspopup="dialog"
            >
              Machine: {machineLabel}
            </Button>
            {file === null ? null : (
              <Drawer label="Versions" title="Versions" wide>
                <VersionsPanel lab={lab} ready={versionReady} onServer={onServer} current={current} onRestored={putBack} />
              </Drawer>
            )}
            <SolutionButton lab={lab} frame={frame} inBrowser={showing && !onServer && loaded} />
            {onServer ? null : (
              <Drawer label="?" title="How to ask the model from your notebook">
                <AskModelHelp />
              </Drawer>
            )}
            {showing || (autoStart && !start.isError && !stoppedByUs) ? null : (
              <Button
                variant="primary"
                onClick={() => {
                  open();
                }}
                disabled={start.isPending}
              >
                Start
              </Button>
            )}
            {showing && !onServer ? (
              <Button
                aria-expanded={panelOpen}
                onClick={() => {
                  setPanelOpen((value) => !value);
                }}
              >
                {panelOpen ? 'Hide lab panel' : 'Show lab panel'}
              </Button>
            ) : null}
          </span>
        </header>
        {!showing && offer.lab_allows !== 'browser' ? (
          <p className="border-b border-line px-3 py-2 text-sm text-muted">
            {offer.lab_allows === 'either' ? minutesLine(offer) : 'Your faculty set this lab to run on a CPU server.'}
          </p>
        ) : null}
        {showing && !onServer ? (
          <div className="border-b border-line px-3 py-2">
            <CommandBar
              frame={frame}
              disabled={!pythonReady}
              onSave={save}
              onDownload={download}
              onShortcuts={() => {
                setShowingShortcuts(true);
              }}
            />
          </div>
        ) : null}
        {showing && !onServer ? (
          <div className="flex flex-col lg:flex-row">
            {sections.length > 0 ? (
              <aside aria-label="Instructions" className="max-h-[50vh] w-full shrink-0 overflow-y-auto border-b border-line p-3 lg:h-[75vh] lg:max-h-none lg:w-72 lg:border-r lg:border-b-0">
                <div className="flex flex-col gap-4">
                  <Sections sections={sections} selected={experiment} onSelect={setPicked} />
                  {labPanel}
                </div>
              </aside>
            ) : null}
            <div className="relative min-w-0 flex-1">
              <iframe
                key={frameKey}
                ref={frame}
                title={`Notebook for ${notebook.title}`}
                src={notebook.address}
                aria-busy={!pythonReady}
                onLoad={() => {
                  setLoaded(true);
                }}
                className="block h-[70vh] w-full bg-canvas lg:h-[75vh]"
              />
              {waitedLong || pythonReady ? null : kernel === null ? (
                <NotebookLoading label={loaded ? STARTING_PYTHON : PREPARING_BROWSER} />
              ) : (
                <p
                  role="status"
                  className="absolute top-2 right-2 rounded-pill border border-line bg-bg px-3 py-1 text-xs text-muted shadow-card"
                >
                  {STARTING_PYTHON}
                </p>
              )}
            </div>
            {panelOpen ? (
              <aside aria-label={sections.length > 0 ? 'AI helper' : 'Lab tools'} className="max-h-[70vh] w-full shrink-0 overflow-y-auto border-t border-line p-3 lg:h-[75vh] lg:max-h-none lg:w-80 lg:border-t-0 lg:border-l">
                <Tabs
                  label="Lab tools"
                  selected={tab}
                  onSelect={setTab}
                  tabs={[
                    { id: 'lab', label: 'Lab', panel: labPanel },
                    { id: 'datasets', label: 'Datasets', panel: <DatasetsPanel lab={lab} /> },
                    { id: 'contents', label: 'Contents', panel: <ContentsPanel frame={frame} /> },
                    {
                      id: 'ask',
                      label: 'Ask AI',
                      panel: (
                        <div className="flex flex-col gap-4">
                          <NotebookAiPanel
                            experiment={experiment}
                            lab={lab}
                            lastError={lastError}
                            code={() => activeCellSource(frame.current) ?? ''}
                            accept={(code, mark) => insertSuggestedCell(frame.current, code, mark)}
                            count={() => cellCount(frame.current)}
                          />
                          <AskPanel reply={reply} />
                        </div>
                      ),
                    },
                  ]}
                />
              </aside>
            ) : null}
          </div>
        ) : null}
      </section>
      {showing && !onServer ? null : <Panel title="About this lab">{labPanel}</Panel>}
      {start.isPending && !autoStart ? (
        <LoadingState label={onServer || machine.kind !== 'browser' ? STARTING_SERVER : PREPARING_BROWSER} />
      ) : null}
      {start.isError ? (
        <ErrorState
          title="Your notebook could not start"
          detail={start.error instanceof StudioApiError ? start.error.message : COULD_NOT_START}
          onRetry={() => {
            open();
          }}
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
      {choosingMachine ? (
        <MachineDialog
          offer={offer}
          value={machine}
          running={showing}
          onChoose={choose}
          onClose={() => {
            setChoosingMachine(false);
          }}
          extra={<NotebookPanels lab={lab} onServer={onServer} current={current} place={place} />}
        />
      ) : null}
      {showingShortcuts ? (
        <ShortcutsDialog
          onClose={() => {
            setShowingShortcuts(false);
          }}
        />
      ) : null}
    </div>
  );
}
