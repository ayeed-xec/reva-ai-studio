import { Icon } from '../../../ui/Icon';
import type { StoryColumn, StoryFile } from './format';
import type { Machine } from './kernel';

const WIDTH = 72;
const HEIGHT = 22;

const count = (value: number) => value.toLocaleString('en-IN');

function Shape({ bars, name }: { bars: readonly number[]; name: string }) {
  const top = Math.max(...bars, 1);
  const slot = WIDTH / bars.length;
  return (
    <svg
      role="img"
      aria-label={`How the values of ${name} are spread`}
      viewBox={`0 0 ${String(WIDTH)} ${String(HEIGHT)}`}
      className="h-5.5 w-18 shrink-0"
    >
      {bars.map((bar, place) => {
        const height = bar === 0 ? 0 : Math.max((bar / top) * HEIGHT, 1.5);
        return (
          <rect
            key={place}
            x={place * slot}
            y={HEIGHT - height}
            width={Math.max(slot - 1, 1)}
            height={height}
            rx="1"
            className="fill-brand-2"
          />
        );
      })}
    </svg>
  );
}

function Column({ column }: { column: StoryColumn }) {
  return (
    <li className="flex flex-col gap-0.5 py-2.5">
      <div className="flex items-end justify-between gap-3">
        <span className="min-w-0 font-mono text-sm break-words text-ink">{column.name}</span>
        {column.bars === undefined ? null : <Shape bars={column.bars} name={column.name} />}
      </div>
      <div className="flex items-baseline justify-between gap-3 text-xs text-muted">
        <span>{column.about}</span>
        <span className="shrink-0 tabular-nums">{column.range}</span>
      </div>
    </li>
  );
}

export function SourceLink({ file }: { file: StoryFile }) {
  return (
    <a href={file.source_url} target="_blank" rel="noreferrer" className="text-sm text-action underline underline-offset-2">
      {file.source}
    </a>
  );
}

interface DataPanelProps {
  files: readonly StoryFile[];
  packages: readonly string[];
  machine: Machine | null;
  onClose: () => void;
}

export function DataPanel({ files, packages, machine, onClose }: DataPanelProps) {
  return (
    <aside
      aria-label="Data"
      className="absolute inset-y-2.5 right-2.5 z-20 flex w-80 max-w-[calc(100%-1.25rem)] flex-col overflow-y-auto rounded-lg bg-side shadow-pop motion-safe:animate-slide-in xl:static xl:mr-2.5 xl:mb-2.5 xl:shrink-0 xl:shadow-none"
    >
      <header className="flex items-center justify-between pt-4 pr-3 pb-3 pl-5">
        <h2 className="text-base font-semibold text-ink">Data</h2>
        <button
          type="button"
          aria-label="Close the data panel"
          onClick={onClose}
          className="flex size-8 items-center justify-center rounded-pill text-muted hover:bg-hover hover:text-ink"
        >
          <Icon name="close" />
        </button>
      </header>
      {files.map((file) => (
        <section key={file.name} aria-label={file.name} className="flex flex-col gap-3 px-3 pb-6">
          <div className="flex items-start gap-3 rounded-box bg-bg p-4 shadow-card">
            <span className="pt-0.5 text-action">
              <Icon name="dataset" />
            </span>
            <div className="flex min-w-0 flex-col gap-1">
              <span className="font-mono text-sm break-words text-ink">{file.name}</span>
              <span className="text-xs text-muted tabular-nums">{`${count(file.rows)} ${file.unit}, ${file.licence}`}</span>
              <SourceLink file={file} />
            </div>
          </div>
          <p className="px-2 text-sm text-text">{file.about}</p>
          <ul aria-label={`Columns in ${file.name}`} className="flex flex-col px-2">
            {file.columns.map((column) => (
              <Column key={column.name} column={column} />
            ))}
          </ul>
        </section>
      ))}
      <section aria-label="Session" className="mx-3 mt-auto mb-3 rounded-box bg-bg p-4 text-sm shadow-card">
        <h2 className="text-base font-semibold text-ink">Session</h2>
        <dl className="mt-2 grid grid-cols-[auto_1fr] gap-x-4 gap-y-1.5">
          <dt className="text-muted">Compute</dt>
          <dd className="text-text">{machine === null ? 'Starting' : machine.gpu ? 'GPU' : 'CPU'}</dd>
          <dt className="text-muted">Memory</dt>
          <dd className="text-text tabular-nums">{machine === null ? 'Starting' : `${String(machine.memory)} MB`}</dd>
          <dt className="text-muted">Packages</dt>
          <dd className="text-text">{packages.join(', ')}</dd>
        </dl>
      </section>
    </aside>
  );
}
