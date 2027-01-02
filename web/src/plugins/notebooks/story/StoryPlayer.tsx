import { useQuery } from '@tanstack/react-query';
import { useCallback, useEffect, useRef, useState, type ReactNode } from 'react';
import { Link } from 'react-router';
import { PageBar, PageSteps } from '../../../shell/PageBar';
import { QueryStatus } from '../../../shell/QueryStatus';
import { currentUserQuery } from '../../../shell/useRights';
import { Button, ButtonLink, Spinner } from '../../../ui/Button';
import { Icon } from '../../../ui/Icon';
import { Ring } from '../../../ui/Ring';
import { ErrorState } from '../../../ui/states';
import { useStartNotebook, versionQuery, versionsQuery, type NotebookPage, type RestoredNotebookVersion } from '../api';
import { useAsk } from '../AskPanel';
import { MentorMessages } from '../MentorMessages';
import { CannotPutBack } from '../VersionsPanel';
import { ComputeChip } from './ComputeChip';
import { DataPanel } from './DataPanel';
import { Dock } from './Dock';
import { Explore } from './Explore';
import {
  cellsWithOwn,
  chapterSteps,
  emptyProgress,
  isRunnable,
  loadDraft,
  notebookText,
  restoredWork,
  savedWork,
  sourceIn,
  type Progress,
  type RunnableCell,
  type Story,
  type StoryCell,
  type ControlValue,
} from './format';
import { Submit } from './HandIn';
import { CodeStep, Prose, Question } from './StoryCells';
import { Overview } from './Overview';
import { useKeepOnServer, type SaveState } from './useKeepOnServer';
import { useStory, type StoryState } from './useStory';

const NEWER_BY_MS = 60_000;
const ROOM_FOR_DATA = 1280;
const LAB_CHANGED = 'This save is from before your faculty corrected the lab, so it cannot be put back. Open it to copy your code.';

interface PlayerProps {
  lab: string;
  notebook: NotebookPage;
  story: Story;
}

export default function StoryPlayer({ lab, notebook, story }: PlayerProps) {
  const me = useQuery(currentUserQuery);
  return (
    <QueryStatus query={me} loading="Opening your lab" failure="Your lab could not be opened">
      {({ id }) => <Restore lab={lab} notebook={notebook} story={story} person={id} />}
    </QueryStatus>
  );
}

function Restore(props: PlayerProps & { person: string }) {
  const { lab, person, story } = props;
  const [draft] = useState(() => loadDraft(person, lab));
  const versions = useQuery({ ...versionsQuery(lab), staleTime: Infinity });
  const newest = versions.data?.versions[0];
  const newer = newest !== undefined && Date.parse(newest.saved_at) > (draft?.savedAt ?? 0) + NEWER_BY_MS ? newest.id : null;
  const version = useQuery({ ...versionQuery(lab, newer ?? ''), enabled: newer !== null, staleTime: Infinity });
  const [initial, setInitial] = useState<Progress | null>(null);
  const [withoutSaves, setWithoutSaves] = useState(false);
  const failed = versions.isError || (newer !== null && version.isError);
  const settled = !versions.isPending && (newer === null || !version.isPending) && (!failed || withoutSaves);
  if (initial === null && settled) {
    const work = version.data === undefined ? null : savedWork(story, version.data.cells);
    const mine = draft ?? emptyProgress;
    const sent = newest !== undefined && Date.parse(newest.saved_at) >= mine.savedAt;
    setInitial({ ...mine, ...work, unsaved: work === null && mine.unsaved && !sent });
  }
  if (initial === null && failed) {
    return (
      <div className="flex flex-col items-center gap-4">
        <ErrorState
          title="Your saved work could not be loaded"
          detail="It is safe. Check your connection, then try again."
          onRetry={() => {
            void (versions.isError ? versions.refetch() : version.refetch());
          }}
        />
        {draft === null ? null : (
          <Button
            variant="ghost"
            onClick={() => {
              setWithoutSaves(true);
            }}
          >
            Carry on with the copy in this browser
          </Button>
        )}
      </div>
    );
  }
  if (initial === null) {
    return (
      <p role="status" className="flex items-center gap-2 py-6 text-sm text-muted">
        <Spinner className="size-4 text-action" />
        Finding your place
      </p>
    );
  }
  const outdated = version.data !== undefined && savedWork(story, version.data.cells) === null ? newer : null;
  return <Player {...props} initial={initial} outdated={outdated} />;
}

function Notice({ children, action }: { children: string; action?: ReactNode }) {
  return (
    <div role="alert" className="flex flex-wrap items-center justify-center gap-x-4 gap-y-2 bg-warn-bg px-6 py-2 text-sm text-warn">
      <p>{children}</p>
      {action}
    </div>
  );
}

const saveWords: Record<SaveState, string> = {
  none: '',
  unsaved: 'Save',
  saving: 'Saving',
  saved: 'Saved',
  failed: '',
};

function SaveControl({ status, onSave }: { status: SaveState; onSave: () => void }) {
  if (status === 'none' || status === 'failed') {
    return null;
  }
  return (
    <span className="max-sm:hidden">
      {status === 'saved' ? (
        <span role="status" className="flex items-center gap-1.5 text-sm text-muted">
          <Icon name="check" size={14} />
          {saveWords.saved}
        </span>
      ) : (
        <Button size="sm" busy={status === 'saving'} onClick={onSave}>
          {saveWords[status]}
        </Button>
      )}
    </span>
  );
}

interface OpenPlayerProps extends PlayerProps {
  person: string;
  initial: Progress;
  outdated: string | null;
}

function Player({ lab, notebook, story, person, initial, outdated }: OpenPlayerProps) {
  const state = useStory({ lab, person, story, initial });
  const { progress, runs, python, latest, run, call, goTo } = state;
  const { keep, status: saving } = useKeepOnServer(lab, story, state);
  const start = useStartNotebook(lab);
  const { mutate: begin } = start;
  const begun = useRef(false);
  const { reply, ask } = useAsk(notebook.title);
  const files = story.files ?? [];
  const [dataOpen, setDataOpen] = useState(() => window.innerWidth >= ROOM_FOR_DATA);
  const [asking, setAsking] = useState<string | null>(null);
  const heading = useRef<HTMLHeadingElement>(null);
  const moved = useRef(false);
  const page = useRef<HTMLDivElement>(null);
  const active = useRef<string | null>(null);

  useEffect(() => {
    if (!begun.current) {
      begun.current = true;
      begin(undefined);
    }
  }, [begin]);

  const place = story.chapters.findIndex((chapter) => chapter.id === progress.chapter);
  const chapter = story.chapters[place];
  const next = story.chapters[place + 1];
  const previous = story.chapters[place - 1];

  useEffect(() => {
    if (moved.current) {
      moved.current = false;
      heading.current?.focus({ preventScroll: true });
      heading.current?.scrollIntoView({ block: 'center' });
      if (page.current !== null) {
        page.current.scrollTop = 0;
      }
    }
  }, [progress.chapter]);

  useEffect(() => {
    const cells = page.current;
    const remember = (event: FocusEvent) => {
      const cell = event.target instanceof Element ? event.target.closest('[data-cell]') : null;
      active.current = cell?.getAttribute('data-cell') ?? active.current;
    };
    cells?.addEventListener('focusin', remember);
    return () => {
      cells?.removeEventListener('focusin', remember);
    };
  }, [progress.chapter]);

  const go = (id: string | null) => {
    moved.current = true;
    if (chapter !== undefined) {
      keep(`Chapter ${String(place + 1)}: ${chapter.title}`);
    }
    active.current = null;
    goTo(id);
  };

  const totals = story.chapters.map((each) => chapterSteps(story, each.id, progress));
  const done = totals.reduce((sum, each) => sum + each.done, 0);
  const total = totals.reduce((sum, each) => sum + each.total, 0);

  const inChapter = chapter === undefined ? [] : cellsWithOwn(story, progress).filter((cell) => cell.chapter === chapter.id);
  const runnable = inChapter.filter((cell) => isRunnable(cell)).filter((cell) => cell.kind !== 'setup');

  const focusCell = (id: string) => {
    const cell = page.current?.querySelector<HTMLElement>(`[data-cell="${id}"] .cm-content`);
    cell?.focus({ preventScroll: true });
    cell?.scrollIntoView({ block: 'center' });
  };

  const addAfter = (id: string | undefined) => {
    if (id !== undefined) {
      const added = state.add(id);
      window.setTimeout(() => {
        focusCell(added);
      });
    }
  };

  const runCell = (cell: RunnableCell, advance: boolean) => {
    run(cell);
    const following = runnable[runnable.findIndex(({ id }) => id === cell.id) + 1];
    if (advance && following !== undefined) {
      focusCell(following.id);
    }
  };

  const renderCell = (cell: StoryCell) => {
    switch (cell.kind) {
      case 'text':
        return <Prose key={cell.id} inset text={cell.source} />;
      case 'setup':
        return null;
      case 'explore':
        return <ExploreStep key={cell.id} cell={cell} call={call} />;
      case 'question':
        return (
          <Question
            key={cell.id}
            cell={cell}
            answer={progress.answers[cell.id]}
            onAnswer={(option) => {
              state.answer(cell, option);
            }}
          />
        );
      case 'code':
      case 'task':
        return (
          <CodeStep
            key={cell.id}
            cell={cell}
            source={sourceIn(progress, cell)}
            run={runs[cell.id]}
            done={progress.done[cell.id] === true}
            pythonReady={python === 'ready'}
            reply={asking === cell.id ? reply : null}
            onEdit={(source) => {
              state.edit(cell, source);
            }}
            onRun={(advance) => {
              runCell(cell, advance);
            }}
            onStop={state.restart}
            onAsk={(request) => {
              setAsking(cell.id);
              ask(request);
            }}
            onAdd={() => {
              addAfter(cell.id);
            }}
            onRemove={() => {
              state.remove(cell.id);
            }}
          />
        );
    }
  };

  const restore = (restored: RestoredNotebookVersion) => {
    const work = restored.notebook === null ? null : restoredWork(story, restored.notebook);
    if (work === null) {
      return Promise.reject(new CannotPutBack(LAB_CHANGED));
    }
    state.restore(work);
    return Promise.resolve();
  };

  const busy = Object.values(runs).some((each) => each.state !== 'finished');

  const bar = (
    <>
      <PageBar>
        <div className="flex min-w-0 items-center gap-2 text-sm">
          <Link to="/labs" className="hidden shrink-0 rounded-box text-muted no-underline hover:text-ink sm:inline">
            My labs
          </Link>
          <span aria-hidden="true" className="hidden text-muted sm:inline">
            /
          </span>
          <button
            type="button"
            className="truncate rounded-box font-medium text-ink"
            onClick={() => {
              go(null);
            }}
          >
            {story.title}
          </button>
        </div>
        <div className="flex shrink-0 items-center gap-3">
          <span className="flex items-center gap-2 text-sm whitespace-nowrap text-muted tabular-nums">
            <Ring part={total === 0 ? 0 : done / total} />
            <span className="max-sm:sr-only">{`${String(done)} of ${String(total)} steps`}</span>
          </span>
          <SaveControl
            status={saving}
            onSave={() => {
              keep('');
            }}
          />
          <ComputeChip machine={state.machine} busy={busy} />
        </div>
      </PageBar>
      <PageSteps
        label="Chapters"
        steps={story.chapters.map((each, at) => ({
          id: each.id,
          title: each.title,
          done: (totals[at]?.total ?? 0) > 0 && totals[at]?.done === totals[at]?.total,
        }))}
        current={progress.chapter}
        onOpen={go}
      />
      <MentorMessages lab={lab} />
      {python === 'failed' ? (
        <Notice
          action={
            <Button size="sm" onClick={state.restart}>
              Start Python again
            </Button>
          }
        >
          Python is not running. Your work is safe.
        </Notice>
      ) : null}
      {saving === 'failed' ? (
        <Notice
          action={
            <Button
              size="sm"
              onClick={() => {
                keep('');
              }}
            >
              Save now
            </Button>
          }
        >
          {state.saved
            ? 'Your latest changes are only in this browser. Check your connection.'
            : 'Your latest changes are not saved. Keep this page open and check your connection.'}
        </Notice>
      ) : null}
      {outdated === null ? null : (
        <Notice
          action={
            <ButtonLink size="sm" to={`/notebooks/${lab}/versions/${outdated}`}>
              See my earlier code
            </ButtonLink>
          }
        >
          Your faculty corrected this lab after your last save.
        </Notice>
      )}
    </>
  );

  if (chapter === undefined) {
    return (
      <div data-fill="" className="flex min-h-0 flex-1 flex-col">
        {bar}
        <Overview
          lab={lab}
          assignment={notebook.grading_assignment}
          story={story}
          progress={progress}
          onStart={go}
          current={() => Promise.resolve(notebookText(story, latest.current))}
          onRestored={restore}
        />
      </div>
    );
  }

  const chapterDone = totals[place]?.done === totals[place]?.total;

  return (
    <div data-fill="" className="flex min-h-0 flex-1 flex-col">
      {bar}
      <div className="relative flex min-h-0 flex-1">
      <div className="relative flex min-w-0 flex-1">
      <div ref={page} className="min-h-0 min-w-0 flex-1 overflow-y-auto">
        <article className="mx-auto flex w-full max-w-3xl flex-col gap-9 px-4 pt-6 pb-32 sm:px-6 lg:pt-10">
          <header className="flex flex-col gap-3">
            <p className="flex items-center gap-3 text-sm text-muted tabular-nums">
              <span aria-hidden="true" className="flex gap-1">
                {story.chapters.map((each, at) => (
                  <span key={each.id} className={`h-1 rounded-pill ${at === place ? 'w-7 bg-brand' : at < place ? 'w-3 bg-brand/45' : 'w-3 bg-line-strong'}`} />
                ))}
              </span>
              {`Part ${String(place + 1)} of ${String(story.chapters.length)}`}
            </p>
            <h1 ref={heading} tabIndex={-1} className="text-2xl font-medium tracking-[-0.035em] text-ink outline-none">
              {chapter.title}
            </h1>
            <p className="max-w-[58ch] text-md text-muted">{chapter.summary}</p>
          </header>
          {inChapter.map(renderCell)}
          {next === undefined && notebook.grading_assignment !== null ? (
            <Submit
              assignment={notebook.grading_assignment}
              title={story.title}
              left={total - done}
              text={() => notebookText(story, latest.current)}
            />
          ) : null}
          {next === undefined ? null : (
            <footer>
              <button
                type="button"
                aria-label={`Next: ${next.title}`}
                onClick={() => {
                  go(next.id);
                }}
                className={`group flex w-full items-center justify-between gap-6 rounded-lg p-6 text-left ${
                  chapterDone ? 'bg-ink text-bg' : 'bg-bg text-ink shadow-cell hover:shadow-cell-active'
                }`}
              >
                <span className="flex flex-col gap-0.5">
                  <span className={`text-sm ${chapterDone ? 'text-bg/70' : 'text-muted'}`}>Next</span>
                  <span className="text-lg font-medium tracking-tight">{next.title}</span>
                </span>
                <span
                  className={`flex size-11 shrink-0 items-center justify-center rounded-pill motion-safe:transition-transform motion-safe:group-hover:translate-x-1 ${
                    chapterDone ? 'bg-button text-bg' : 'bg-bg text-ink shadow-card'
                  }`}
                >
                  <Icon name="forward" />
                </span>
              </button>
            </footer>
          )}
        </article>
      </div>
        <Dock
          python={python}
          busy={busy}
          data={files.length === 0 ? null : dataOpen}
          onData={() => {
            setDataOpen(!dataOpen);
          }}
          onAdd={() => {
            addAfter(active.current ?? runnable.at(-1)?.id ?? inChapter.at(-1)?.id);
          }}
          onRunAll={
            runnable.length === 0
              ? null
              : () => {
                  runnable.forEach(run);
                }
          }
          onRestart={state.restart}
          onBack={previous === undefined ? null : () => { go(previous.id); }}
          onNext={next === undefined ? null : () => { go(next.id); }}
        />
      </div>
      {files.length > 0 && dataOpen ? (
        <DataPanel
          files={files}
          packages={story.packages}
          machine={state.machine}
          onClose={() => {
            setDataOpen(false);
          }}
        />
      ) : null}
      </div>
    </div>
  );
}

interface ExploreStepProps {
  cell: Extract<StoryCell, { kind: 'explore' }>;
  call: StoryState['call'];
}

function ExploreStep({ cell, call }: ExploreStepProps) {
  const answer = useCallback((values: Record<string, ControlValue>) => call(cell, cell.function, values), [call, cell]);
  return <Explore cell={cell} call={answer} />;
}
