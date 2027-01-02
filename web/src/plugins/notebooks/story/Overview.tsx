import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { Button } from '../../../ui/Button';
import { Icon } from '../../../ui/Icon';
import { versionsQuery, type RestoredNotebookVersion } from '../api';
import { VersionsPanel } from '../VersionsPanel';
import { SourceLink } from './DataPanel';
import { chapterSteps, type Progress, type Story } from './format';
import { DueLine, HandInState } from './HandIn';
import { Prose } from './StoryCells';

function lasts(minutes: number) {
  const hours = minutes / 60;
  return Number.isInteger(hours) ? `${String(hours)} ${hours === 1 ? 'hour' : 'hours'}` : `${String(minutes)} minutes`;
}

interface EarlierSavesProps {
  lab: string;
  current: () => Promise<string | null>;
  onRestored: (restored: RestoredNotebookVersion) => Promise<void>;
}

function EarlierSaves({ lab, current, onRestored }: EarlierSavesProps) {
  const versions = useQuery(versionsQuery(lab));
  const [open, setOpen] = useState(false);
  if ((versions.data?.versions.length ?? 0) === 0) {
    return null;
  }
  return (
    <section aria-label="Earlier saves" className="flex flex-col items-start gap-4">
      <Button
        aria-expanded={open}
        onClick={() => {
          setOpen(!open);
        }}
      >
        {open ? 'Hide earlier saves' : 'Earlier saves'}
      </Button>
      {open ? (
        <div className="w-full min-w-0">
          <VersionsPanel lab={lab} ready onServer={false} current={current} onRestored={onRestored} />
        </div>
      ) : null}
    </section>
  );
}

interface OverviewProps extends EarlierSavesProps {
  assignment: string | null;
  story: Story;
  progress: Progress;
  onStart: (chapter: string) => void;
}

export function Overview({ lab, assignment, story, progress, onStart, current, onRestored }: OverviewProps) {
  const steps = story.chapters.map((chapter) => ({ chapter, ...chapterSteps(story, chapter.id, progress) }));
  const next = steps.find(({ done, total }) => done < total) ?? steps[0];
  const started = steps.some(({ done }) => done > 0);
  const { cover, brief, outcome, files = [], marks = [] } = story;
  return (
    <div className="min-h-0 flex-1 overflow-y-auto">
      <div className="mx-auto flex w-full max-w-5xl flex-col gap-10 px-4 pt-2 pb-16 sm:px-8">
        {cover === undefined ? null : (
          <figure className="m-0 flex flex-col gap-2">
            <img src={cover.image} alt={cover.alt} className="aspect-[16/5] w-full rounded-panel object-cover" />
            <figcaption className="text-sm text-muted">{cover.caption}</figcaption>
          </figure>
        )}
        <section aria-label="About this lab" className="flex flex-wrap items-end justify-between gap-x-10 gap-y-6">
          <div className="flex max-w-2xl min-w-0 flex-1 basis-80 flex-col gap-3">
            <h1 className="text-2xl font-medium tracking-[-0.04em] text-balance text-ink lg:text-3xl">{story.title}</h1>
            <p className="text-md text-muted">{story.tagline}</p>
          </div>
          <div className="flex flex-wrap items-center gap-x-5 gap-y-3">
            <div className="flex flex-col gap-0.5 sm:items-end">
              <span className="text-sm text-muted">{`${String(steps.length)} parts, ${lasts(story.minutes)}`}</span>
              {assignment === null ? null : <DueLine assignment={assignment} />}
            </div>
            <Button
              variant="primary"
              onClick={() => {
                onStart(next?.chapter.id ?? '');
              }}
            >
              {started ? 'Continue' : 'Start the lab'}
            </Button>
          </div>
        </section>
        <div className="grid gap-x-14 gap-y-10 pt-2 lg:grid-cols-[minmax(0,1fr)_18rem]">
          <div className="flex min-w-0 flex-col gap-10">
            {brief === undefined ? null : (
              <section aria-label="The problem" className="flex flex-col gap-3">
                <h2 className="text-lg font-medium tracking-tight text-ink">The problem</h2>
                <Prose text={brief} />
              </section>
            )}
            <section aria-label="What you will do" className="flex flex-col gap-2">
              <h2 className="text-lg font-medium tracking-tight text-ink">What you will do</h2>
              <ol className="flex flex-col">
                {steps.map(({ chapter, done, total }, place) => (
                  <li key={chapter.id}>
                    <button
                      type="button"
                      onClick={() => {
                        onStart(chapter.id);
                      }}
                      className="group -mx-3 flex w-[calc(100%+1.5rem)] items-start gap-4 rounded-box px-3 py-3 text-left hover:bg-side"
                    >
                      <span
                        className={`flex size-7 shrink-0 items-center justify-center rounded-pill text-xs tabular-nums ${
                          total > 0 && done === total ? 'bg-ok-bg text-ok' : 'bg-hover text-text'
                        }`}
                      >
                        {total > 0 && done === total ? <Icon name="check" /> : place + 1}
                      </span>
                      <span className="flex flex-col">
                        <span className="text-base font-medium text-ink group-hover:text-action">{chapter.title}</span>
                        <span className="text-sm text-muted">{chapter.summary}</span>
                      </span>
                    </button>
                  </li>
                ))}
              </ol>
            </section>
            <EarlierSaves lab={lab} current={current} onRestored={onRestored} />
          </div>
          <aside aria-label="Lab details" className="flex flex-col gap-8 text-sm text-text">
            {outcome === undefined ? null : (
              <section className="flex flex-col gap-1.5">
                <h2 className="text-base font-semibold text-ink">What you will hand in</h2>
                <p>{outcome}</p>
                {assignment === null ? null : <HandInState assignment={assignment} parts={steps.length} />}
              </section>
            )}
            {files.map((file) => (
              <section key={file.name} className="flex flex-col items-start gap-1.5">
                <h2 className="text-base font-semibold text-ink">The data</h2>
                <p>{file.about}</p>
                <SourceLink file={file} />
              </section>
            ))}
            <section className="flex flex-col gap-1.5">
              <h2 className="text-base font-semibold text-ink">You will practise</h2>
              <p>{story.skills.join(', ')}</p>
            </section>
            {marks.length === 0 ? null : (
              <section className="flex flex-col gap-1.5">
                <h2 className="text-base font-semibold text-ink">How it is marked</h2>
                <ul className="flex flex-col gap-1.5">
                  {marks.map(({ criterion, points }) => (
                    <li key={criterion} className="flex justify-between gap-4">
                      <span>{criterion}</span>
                      <span className="text-muted tabular-nums">{points}</span>
                    </li>
                  ))}
                </ul>
              </section>
            )}
          </aside>
        </div>
      </div>
    </div>
  );
}
