import { useEffect, useId, useRef, useState } from 'react';
import { Button } from '../../../ui/Button';
import { Segmented } from '../../../ui/Segmented';
import type { ControlValue, ExploreCell, StoryControl } from './format';

const WIDTH = 640;
const HEIGHT = 200;
const LEFT = 44;
const BOTTOM = 24;
const TOP = 12;
const SETTLE_MS = 120;

function niceTop(value: number) {
  const step = 10 ** Math.floor(Math.log10(Math.max(value, 1)));
  return Math.ceil(value / step) * step;
}

interface BarsProps {
  values: readonly number[];
  top: number;
  unit: string;
  labels: readonly string[] | undefined;
}

function Bars({ values, top, unit, labels }: BarsProps) {
  const name = (place: number) => labels?.[place] ?? `${String(place)}:00`;
  const every = Math.max(Math.ceil(values.length / 6), 1);
  const slot = (WIDTH - LEFT) / values.length;
  const peak = values.indexOf(Math.max(...values));
  const plot = HEIGHT - TOP - BOTTOM;
  const highest = `${String(Math.round(values[peak] ?? 0))} ${unit}`;
  const label =
    labels === undefined
      ? `Busiest at ${String(peak)}:00 with ${highest}; ${String(Math.round(values.reduce((sum, value) => sum + value, 0)))} ${unit} over the day`
      : `Highest at ${name(peak)}: ${highest}`;
  return (
    <figure className="m-0 flex flex-col gap-2">
      <svg role="img" aria-label={label} viewBox={`0 0 ${String(WIDTH)} ${String(HEIGHT)}`} className="block h-auto w-full">
        {[0, 0.5, 1].map((part) => (
          <g key={part}>
            <line x1={LEFT} x2={WIDTH} y1={TOP + plot * (1 - part)} y2={TOP + plot * (1 - part)} className="stroke-line" />
            <text x={LEFT - 8} y={TOP + plot * (1 - part) + 4} textAnchor="end" className="fill-muted font-mono text-xs">
              {Math.round(top * part)}
            </text>
          </g>
        ))}
        {values.map((value, hour) => {
          const height = Math.max((Math.max(value, 0) / top) * plot, 1);
          return (
            <g key={hour}>
              <rect
                x={LEFT + hour * slot + 2}
                y={TOP + plot - height}
                width={slot - 4}
                height={height}
                rx="3"
                className={hour === peak ? 'fill-action' : 'fill-line-strong'}
              >
                <title>{`${name(hour)}, ${String(Math.round(value))} ${unit}`}</title>
              </rect>
              {hour % every === 0 ? (
                <text x={LEFT + (hour + 0.5) * slot} y={HEIGHT - 6} textAnchor="middle" className="fill-muted font-mono text-xs">
                  {name(hour)}
                </text>
              ) : null}
            </g>
          );
        })}
      </svg>
      <figcaption className="text-sm text-text">{label}.</figcaption>
    </figure>
  );
}

function Control({ control, value, onChange }: { control: StoryControl; value: ControlValue; onChange: (value: ControlValue) => void }) {
  const id = useId();
  const { choices } = control;
  if (choices !== undefined) {
    return (
      <div className="flex flex-col gap-1.5">
        <span className="text-sm font-medium text-ink">{control.label}</span>
        <Segmented
          label={control.label}
          options={choices.map((choice) => ({ value: String(choice.value), label: choice.label }))}
          value={String(value)}
          onChange={(next) => {
            onChange(choices.find((choice) => String(choice.value) === next)?.value ?? next);
          }}
        />
      </div>
    );
  }
  return (
    <div className="flex min-w-48 flex-1 flex-col gap-1.5">
      <label htmlFor={id} className="flex justify-between text-sm font-medium text-ink">
        {control.label}
        <span className="font-mono text-action">{control.unit === undefined ? value : `${String(value)} ${control.unit}`}</span>
      </label>
      <input
        id={id}
        type="range"
        min={control.min}
        max={control.max}
        step={control.step}
        value={value}
        onChange={(event) => {
          onChange(event.target.valueAsNumber);
        }}
        className="slider w-full"
      />
    </div>
  );
}

interface ExploreProps {
  cell: ExploreCell;
  call: (values: Record<string, ControlValue>) => Promise<number[]>;
}

export function Explore({ cell, call }: ExploreProps) {
  const [values, setValues] = useState(() => Object.fromEntries(cell.controls.map(({ name, value }) => [name, value])));
  const [opened, setOpened] = useState(false);
  const [busy, setBusy] = useState(false);
  const [answer, setAnswer] = useState<readonly number[] | null>(null);
  const [top, setTop] = useState(1);
  const [problem, setProblem] = useState<string | null>(null);
  const asked = useRef(0);

  useEffect(() => {
    if (!opened) {
      return undefined;
    }
    const timer = window.setTimeout(() => {
      asked.current += 1;
      const turn = asked.current;
      setBusy(true);
      call(values).then(
        (next) => {
          if (turn === asked.current) {
            setAnswer(next);
            setTop((current) => Math.max(current, niceTop(Math.max(...next))));
            setProblem(null);
            setBusy(false);
          }
        },
        (error: unknown) => {
          if (turn === asked.current) {
            setProblem(
              error instanceof Error && error.message.startsWith('This step uses')
                ? error.message
                : `Your ${cell.function} could not answer. Run the step above again, then come back.`,
            );
            setOpened(false);
            setBusy(false);
          }
        },
      );
    }, SETTLE_MS);
    return () => {
      window.clearTimeout(timer);
    };
  }, [opened, values, call, cell.function]);

  return (
    <section aria-label={cell.title} className="flex flex-col gap-6 rounded-lg bg-bg p-5 shadow-cell sm:p-8">
      <div>
        <h3 className="text-lg font-medium tracking-tight text-ink">{cell.title}</h3>
        <p className="mt-1 text-sm text-muted">
          Move the controls. Every bar comes from your own code.
        </p>
      </div>
      <div className="flex flex-wrap items-end gap-5">
        {cell.controls.map((control) => (
          <Control
            key={control.name}
            control={control}
            value={values[control.name] ?? control.value}
            onChange={(next) => {
              setValues((current) => ({ ...current, [control.name]: next }));
            }}
          />
        ))}
      </div>
      {answer === null ? (
        <div>
          <Button
            variant="primary"
            busy={busy}
            onClick={() => {
              setOpened(true);
            }}
          >
            Ask my model
          </Button>
        </div>
      ) : (
        <Bars values={answer} top={top} unit={cell.unit} labels={cell.labels} />
      )}
      {problem === null ? null : (
        <p role="alert" className="rounded-box bg-warn-bg px-3 py-2 text-sm text-warn">
          {problem}
        </p>
      )}
    </section>
  );
}
