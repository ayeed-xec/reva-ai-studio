import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import { Link, useSearchParams } from 'react-router';
import { StudioApiError } from '../../api/client';
import { PageBar } from '../../shell/PageBar';
import { NotebookPanels } from '../../shell/Panels';
import type { LabFile } from '../../shell/plugin';
import { Button, ButtonLink, Spinner } from '../../ui/Button';
import { Dialog } from '../../ui/Dialog';
import { Icon } from '../../ui/Icon';
import { MenuButton } from '../../ui/Menu';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { EmptyState, ErrorState, Skeleton } from '../../ui/states';
import { Tabs } from '../../ui/Tabs';
import { useToasts } from '../../ui/toasts';
import { AskModelHelp } from './AskModelPanel';
import { AskPanel, useAsk } from './AskPanel';
import {
  isAskRequest,
  isSubmittable,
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
import { MachineDialog, minutesLine, remember, startingMachine } from './MachineDialog';
import { ContentsPanel, MachineChip, NotebookDock, ShortcutsDialog, useSaveWatch } from './NotebookToolbar';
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
const SLOW_AFTER_MS = 25_000;
const COPY_EVERY_MS = 60_000;
const AUTOSAVE_EVERY_MS = 60_000;
const BEACON_LIMIT = 60_000;

const ROOM_FOR_PANEL = 1280;

function NotebookLoading({ label, onReopen }: { label: string; onReopen: (() => void) | null }) {
  const [slow, setSlow] = useState(false);
  useEffect(() => {
    const wait = window.setTimeout(() => {
      setSlow(true);
    }, SLOW_AFTER_MS);
    return () => {
      window.clearTimeout(wait);
    };
  }, []);
  return (
    <div role="status" className="absolute inset-0 overflow-hidden bg-bg px-4 pt-6 sm:px-6">
      <div className="mx-auto flex max-w-[820px] flex-col gap-6">
        <p className="flex items-center gap-2.5 text-sm text-muted">
          <Spinner className="size-4 text-action" />
          {label}
        </p>
        {slow && onReopen !== null ? (
          <div className="flex flex-wrap items-center justify-between gap-3 rounded-box bg-side px-4 py-3">
            <p className="text-sm text-text">This is taking longer than usual. Your work is safe.</p>
            <Button size="sm" onClick={onReopen}>
              Open it again
            </Button>
          </div>
        ) : null}
        <div aria-hidden="true" className="flex flex-col gap-6">
          <Skeleton className="h-8 w-2/5" />
          {['h-28', 'h-44', 'h-20'].map((height) => (
            <div key={height} className="flex gap-3 rounded-lg p-1.5 shadow-cell">
              <Skeleton className="m-1.5 size-9 shrink-0 rounded-pill" />
              <Skeleton className={`flex-1 rounded-[15px] ${height}`} />
            </div>
          ))}
        </div>
      </div>
    </div>
  );
}

function Warning({ children }: { children: ReactNode }) {
  return (
    <p role="status" className="rounded-box bg-warn-bg px-4 py-2.5 text-sm text-warn">
      {children}
    </p>
  );
}

interface WorkspaceProps {
  lab: string;
  notebook: Notebook;
}

export default function NotebookWorkspace({ lab, notebook }: WorkspaceProps) {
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
  const [panelOpen, setPanelOpen] = useState(() => window.innerWidth >= ROOM_FOR_PANEL);
  const [showingVersions, setShowingVersions] = useState(false);
  const [showingModelHelp, setShowingModelHelp] = useState(false);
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

  const labPanel = (
    <LabPanel objective={notebook.objective} steps={notebook.steps} assignment={notebook.grading_assignment} />
  );
  const uploadPage = notebook.grading_assignment === null ? null : `/grading/assignments/${notebook.grading_assignment}`;
  const opening = autoStart && !start.isError && !stoppedByUs;
  const isOpen = showing && !onServer && loaded;

  if (!onServer && !notebook.browser_ready) {
    return (
      <div className="flex flex-col gap-7">
        <PageHead title={notebook.title} />
        <EmptyState
          title="Notebooks are not set up on this server yet"
          detail="Your lab files are safe. Tell your faculty; they can ask the AI Lab administrators to finish the setup."
          action={<ButtonLink to="/labs">Back to labs</ButtonLink>}
        />
      </div>
    );
  }

  const versions = (
    <VersionsPanel lab={lab} ready={versionReady} onServer={onServer} current={current} onRestored={putBack} />
  );
  const notices = (
    <>
      <MentorMessages lab={lab} />
      {notebook.gpu_follows_turns === true ? <SeatPanel lab={lab} /> : null}
      {!onServer && notebook.datasets_too_large ? (
        <Warning>
          This lab&apos;s datasets are larger than a notebook in your browser can hold, so they are not in your datasets
          folder here. The lab needs a REVA server notebook; ask your faculty to switch it.
        </Warning>
      ) : null}
    </>
  );
  const dialogs = (
    <>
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
      {showingVersions ? (
        <Dialog
          title="Earlier versions"
          wide
          onClose={() => {
            setShowingVersions(false);
          }}
        >
          {versions}
        </Dialog>
      ) : null}
      {showingModelHelp ? (
        <Dialog
          title="Use AI in your code"
          wide
          onClose={() => {
            setShowingModelHelp(false);
          }}
        >
          <AskModelHelp />
        </Dialog>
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
    </>
  );
  const changeMachine = () => {
    setChoosingMachine(true);
  };

  if (!onServer && (showing || opening)) {
    const experiments = sections.length > 0 ? <Sections sections={sections} selected={experiment} onSelect={setPicked} /> : null;
    return (
      <div data-fill="" className="flex min-h-0 flex-1 flex-col">
        <PageBar>
          <div className="flex min-w-0 items-center gap-2 text-sm">
            <Link to="/labs" className="hidden shrink-0 rounded-box text-muted no-underline hover:text-ink sm:inline">
              My labs
            </Link>
            <span aria-hidden="true" className="hidden text-muted sm:inline">
              /
            </span>
            <h1 className="truncate font-medium text-ink">{notebook.title}</h1>
          </div>
          <div className="flex shrink-0 items-center gap-2 sm:gap-3">
            {isOpen ? <span className="hidden text-sm whitespace-nowrap text-muted tabular-nums lg:inline">{saved}</span> : null}
            <MachineChip choice={machine} busy={kernel === 'busy'} onPress={changeMachine} />
            <MenuButton
              size="sm"
              label={<span className="max-sm:hidden">More</span>}
              accessibleName="More notebook actions"
              align="start"
              items={[
                { label: 'Save now', onSelect: save, disabled: !isOpen },
                {
                  label: 'Save version',
                  disabled: !versionReady,
                  onSelect: () => {
                    setSavingVersion(true);
                  },
                },
                ...(file === null
                  ? []
                  : [
                      {
                        label: 'Earlier versions',
                        onSelect: () => {
                          setShowingVersions(true);
                        },
                      },
                    ]),
                {
                  label: 'Download notebook',
                  disabled: !isOpen,
                  onSelect: () => {
                    download('ipynb');
                  },
                },
                {
                  label: 'Download as Python',
                  disabled: !isOpen,
                  onSelect: () => {
                    download('py');
                  },
                },
                ...(uploadPage === null ? [] : [{ kind: 'link' as const, label: 'Upload a file instead', to: uploadPage }]),
                { label: 'Change machine', onSelect: changeMachine },
                {
                  label: 'Use AI in your code',
                  onSelect: () => {
                    setShowingModelHelp(true);
                  },
                },
                {
                  label: 'Keyboard shortcuts',
                  onSelect: () => {
                    setShowingShortcuts(true);
                  },
                },
              ]}
            />
            {notebook.grading_assignment === null ? null : (
              <Button size="sm" variant="primary" aria-label="Submit my work" onClick={submitWork} disabled={!isOpen} busy={submitSaved.isPending}>
                <span className="sm:hidden">Submit</span>
                <span className="max-sm:hidden">Submit my work</span>
              </Button>
            )}
          </div>
        </PageBar>
        <div className="flex max-h-[40vh] shrink-0 flex-col gap-2 overflow-y-auto px-4 pb-3 empty:hidden sm:px-6">{notices}</div>
        <div className="relative flex min-h-0 flex-1">
          {experiments === null ? null : (
            <aside aria-label="Instructions" className="hidden w-72 shrink-0 overflow-y-auto pr-4 pb-8 pl-6 lg:block">
              <div className="flex flex-col gap-8 pt-2">
                {experiments}
                {labPanel}
              </div>
            </aside>
          )}
          <section aria-label="Notebook" className="relative min-w-0 flex-1">
            {showing ? (
              <iframe
                key={frameKey}
                ref={frame}
                title={`Notebook for ${notebook.title}`}
                src={notebook.address}
                aria-busy={!pythonReady}
                onLoad={() => {
                  setLoaded(true);
                }}
                className="absolute inset-0 block size-full bg-bg"
              />
            ) : null}
            {kernel === null && !waitedLong ? (
              <NotebookLoading
                key={`loading-${String(frameKey)}`}
                label={loaded ? STARTING_PYTHON : PREPARING_BROWSER}
                onReopen={
                  showing
                    ? () => {
                        setLoaded(false);
                        setFrameKey((now) => now + 1);
                      }
                    : null
                }
              />
            ) : null}
            {showing && loaded ? (
              <NotebookDock
                frame={frame}
                python={pythonReady ? 'ready' : waitedLong ? 'failed' : 'starting'}
                busy={kernel === 'busy'}
                panel={panelOpen}
                onPanel={() => {
                  setPanelOpen(!panelOpen);
                }}
              />
            ) : null}
          </section>
          {panelOpen ? (
            <aside
              aria-label={experiments === null ? 'Lab tools' : 'AI helper'}
              className="absolute inset-y-2.5 right-2.5 z-9 w-88 max-w-[calc(100%-1.25rem)] overflow-y-auto rounded-lg bg-bg p-4 shadow-pop motion-safe:animate-slide-in xl:static xl:mr-2.5 xl:mb-2.5 xl:ml-1 xl:shrink-0 xl:shadow-cell"
            >
              <button
                type="button"
                aria-label="Close the lab panel"
                onClick={() => {
                  setPanelOpen(false);
                }}
                className="absolute top-5 right-3 flex size-8 items-center justify-center rounded-pill text-muted hover:bg-hover hover:text-ink"
              >
                <Icon name="close" size={14} />
              </button>
              <Tabs
                label="Lab tools"
                selected={tab}
                onSelect={setTab}
                tabs={[
                  {
                    id: 'lab',
                    label: 'Lab',
                    panel: (
                      <div className="flex flex-col items-start gap-6">
                        {experiments === null ? null : <div className="w-full lg:hidden">{experiments}</div>}
                        {labPanel}
                        <SolutionButton lab={lab} frame={frame} inBrowser={isOpen} />
                      </div>
                    ),
                  },
                  { id: 'datasets', label: 'Data', panel: <DatasetsPanel lab={lab} /> },
                  { id: 'contents', label: 'Outline', panel: <ContentsPanel frame={frame} /> },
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
        {dialogs}
      </div>
    );
  }

  const starting = start.isPending || (opened && onServer && notebook.server === 'starting');
  return (
    <div className="flex flex-col gap-7">
      <PageHead
        title={notebook.title}
        actions={
          <>
            {uploadPage === null ? null : <ButtonLink to={uploadPage}>Submit my work</ButtonLink>}
            {showing ? (
              <>
                {versionReady ? (
                  <Button
                    onClick={() => {
                      setSavingVersion(true);
                    }}
                  >
                    Save version
                  </Button>
                ) : null}
                <Button
                  onClick={() => {
                    stop.mutate();
                  }}
                  busy={stop.isPending}
                >
                  Stop notebook
                </Button>
                <ButtonLink variant="primary" to={notebook.address} target="_blank" rel="noopener noreferrer">
                  Open my notebook
                </ButtonLink>
              </>
            ) : (
              <Button
                variant="primary"
                onClick={() => {
                  open();
                }}
                disabled={starting}
              >
                Start
              </Button>
            )}
          </>
        }
      />
      {notices}
      <section aria-label="Notebook" className="flex flex-wrap items-center justify-between gap-x-6 gap-y-3 rounded-lg bg-side px-6 py-4">
        <div className="flex min-w-0 flex-col gap-0.5">
          <p role="status" className="flex items-center gap-2.5 text-base font-medium text-ink">
            {starting ? (
              <Spinner className="size-4 text-action" />
            ) : (
              <span aria-hidden="true" className={`size-2 shrink-0 rounded-pill ${showing ? 'bg-ok' : 'bg-line-strong'}`} />
            )}
            {starting ? STARTING_SERVER : showing ? 'Your notebook is running' : 'Your notebook is not running'}
          </p>
          <p className="text-sm text-muted">
            {showing
              ? 'It opens in a new tab. It saves there every two minutes, and whenever you press Ctrl+S.'
              : offer.lab_allows === 'either'
                ? minutesLine(offer)
                : 'Press Start to open it. Your work is kept.'}
          </p>
        </div>
        <MachineChip choice={machine} busy={showing} onPress={changeMachine} />
      </section>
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
      {stoppedIdle ? (
        <EmptyState
          title="Your notebook stopped after 30 minutes of no activity"
          detail="Your work is saved. Press Start to open it again."
        />
      ) : null}
      {stoppedByUs ? (
        <EmptyState title="Your notebook is stopped" detail="Your work is saved. Press Start to open it again." />
      ) : null}
      <Panel title="About this lab" actions={<SolutionButton lab={lab} frame={frame} inBrowser={false} />}>
        <div className="flex max-w-[66ch] flex-col gap-6">
          {sections.length === 0 ? null : <Sections sections={sections} selected={experiment} onSelect={setPicked} />}
          {labPanel}
        </div>
      </Panel>
      {file === null ? null : versions}
      {dialogs}
    </div>
  );
}
