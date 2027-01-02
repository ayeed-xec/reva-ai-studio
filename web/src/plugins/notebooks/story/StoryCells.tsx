import { useState } from 'react';
import Markdown, { type Components } from 'react-markdown';
import remarkGfm from 'remark-gfm';
import { Button, Spinner } from '../../../ui/Button';
import { ConfirmButton } from '../../../ui/Dialog';
import { Icon } from '../../../ui/Icon';
import type { AskMode, AskRequest } from '../api';
import { AskPanel, type AskReply } from '../AskPanel';
import { CodeEditor } from './CodeEditor';
import { isOwn, workTitle, type QuestionCell, type RunnableCell } from './format';
import type { CellOutput, Usage, Headway } from './kernel';
import { Sound } from './Sound';
import type { CellRun } from './useStory';

const plugins = [remarkGfm];

const components: Components = {
  a: ({ href, children }) => (
    <a href={href} target="_blank" rel="noreferrer">
      {children}
    </a>
  ),
  table: ({ children }) => (
    <div className="overflow-x-auto">
      <table className="textbook-table">{children}</table>
    </div>
  ),
};

export function Prose({ text, inset = false }: { text: string; inset?: boolean }) {
  return (
    <div className={`textbook story ${inset ? 'max-w-[66ch]' : ''}`}>
      <Markdown remarkPlugins={plugins} components={components}>
        {text}
      </Markdown>
    </div>
  );
}

function Output({ output }: { output: CellOutput }) {
  switch (output.kind) {
    case 'text':
      return <pre className="overflow-x-auto font-mono text-sm whitespace-pre-wrap text-ink">{output.text.trimEnd()}</pre>;
    case 'image':
      return (
        <img
          className="h-auto max-w-full"
          alt={output.title === '' ? 'The chart your code drew' : `Chart: ${output.title}`}
          src={`data:image/png;base64,${output.data}`}
        />
      );
    case 'table':
      return (
        <div className="flex flex-col gap-1.5">
          <div className="overflow-x-auto">
            <table className="textbook-table font-mono tabular-nums">
              <thead>
                <tr>
                  <td />
                  {output.columns.map((column) => (
                    <th key={column} scope="col">
                      {column}
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {output.rows.map((row, place) => (
                  <tr key={place}>
                    <th scope="row">{output.index[place]}</th>
                    {row.map((value, column) => (
                      <td key={column}>{value}</td>
                    ))}
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
          {output.total_rows > output.rows.length ? (
            <p className="text-xs text-muted">{`Showing ${String(output.rows.length)} of ${output.total_rows.toLocaleString('en-IN')} rows.`}</p>
          ) : null}
        </div>
      );
    case 'audio':
      return <Sound sound={output} />;
    case 'error':
      return (
        <div role="alert" className="rounded-box bg-err-bg px-3 py-2 text-sm text-err">
          <p className="font-semibold">{output.line === null ? output.name : `${output.name} on line ${String(output.line)}`}</p>
          <p className="font-mono text-xs break-words whitespace-pre-wrap">{output.message}</p>
        </div>
      );
  }
}

function Loading({ headway }: { headway: Headway }) {
  return (
    <div className="flex flex-col gap-2">
      <p className="text-sm text-muted">{headway.label}</p>
      <meter aria-label={headway.label} min={0} max={1} value={headway.part} />
    </div>
  );
}

function Hints({ hints }: { hints: readonly string[] }) {
  const [shown, setShown] = useState(0);
  return (
    <div className="flex flex-col items-start gap-2">
      {shown === 0 ? null : (
        <ol aria-label="Hints" aria-live="polite" className="flex w-full flex-col gap-2">
          {hints.slice(0, shown).map((hint, place) => (
            <li key={hint} className="rounded-box bg-info-bg px-3 py-2 text-sm text-text">
              <span className="font-semibold text-info">{`Hint ${String(place + 1)}. `}</span>
              {hint}
            </li>
          ))}
        </ol>
      )}
      {shown < hints.length ? (
        <Button
          size="sm"
          variant="ghost"
          onClick={() => {
            setShown(shown + 1);
          }}
        >
          {shown === 0 ? 'Give me a hint' : 'Another hint'}
        </Button>
      ) : null}
    </div>
  );
}

function Verdict({ cell, run, done }: { cell: RunnableCell; run: CellRun | undefined; done: boolean }) {
  if (run?.state === 'finished' && run.result !== null && !run.result.passed) {
    return (
      <p role="status" className="rounded-box bg-warn-bg px-3 py-2 text-sm text-warn">
        {run.result.message}
      </p>
    );
  }
  if (cell.kind === 'task' && done && (run === undefined || run.result?.passed === true)) {
    return (
      <p role="status" className="flex items-start gap-2 rounded-box bg-ok-bg px-3 py-2 text-sm text-ok">
        <Icon name="check" />
        <span>{cell.success}</span>
      </p>
    );
  }
  return null;
}

interface CodeStepProps {
  cell: RunnableCell;
  source: string;
  run: CellRun | undefined;
  done: boolean;
  pythonReady: boolean;
  reply: AskReply | null;
  onEdit: (source: string) => void;
  onRun: (advance: boolean) => void;
  onStop: () => void;
  onAsk: (request: AskRequest) => void;
  onAdd: () => void;
  onRemove: () => void;
}

function Result({ run, source, reply, onAsk }: Pick<CodeStepProps, 'run' | 'source' | 'reply' | 'onAsk'>) {
  const error = run?.outputs.find((output) => output.kind === 'error');
  const askFor = (mode: AskMode) => {
    if (error !== undefined) {
      onAsk({ mode, source, error: { ename: error.name, evalue: error.message, traceback: error.traceback } });
    }
  };
  return (
    <>
      {run?.outputs.map((output, place) => (
        <Output key={place} output={output} />
      ))}
      {error === undefined ? null : (
        <div className="flex gap-2">
          <Button
            size="sm"
            onClick={() => {
              askFor('explain');
            }}
          >
            Explain this error
          </Button>
          <Button
            size="sm"
            onClick={() => {
              askFor('hint');
            }}
          >
            Point me to the fix
          </Button>
        </div>
      )}
      {reply === null || error === undefined ? null : <AskPanel reply={reply} />}
    </>
  );
}

const quiet = 'opacity-0 group-hover/cell:opacity-100 group-focus-within/cell:opacity-100 pointer-coarse:opacity-100';

interface RunButtonProps {
  run: CellRun | undefined;
  done: boolean;
  name: string;
  onRun: () => void;
  onStop: () => void;
}

function RunButton({ run, done, name, onRun, onStop }: RunButtonProps) {
  const busy = run !== undefined && run.state !== 'finished';
  return (
    <button
      type="button"
      aria-label={busy ? 'Stop' : name}
      title={busy ? 'Stop' : `${name} (Shift + Enter)`}
      onClick={busy ? onStop : onRun}
      className={`relative flex size-9 shrink-0 items-center justify-center rounded-pill ${
        busy ? 'text-action' : done ? 'bg-side text-ink hover:bg-hover' : 'bg-ink text-bg hover:bg-action'
      }`}
    >
      {busy ? (
        <>
          <Spinner className="absolute inset-0 size-9" />
          <span aria-hidden="true" className="size-2.5 rounded-[3px] bg-current" />
        </>
      ) : (
        <Icon name="run" size={15} />
      )}
    </button>
  );
}

function Count({ run }: { run: CellRun | undefined }) {
  const busy = run !== undefined && run.state !== 'finished';
  const count = busy ? '*' : (run?.count ?? null);
  return (
    <span aria-label={typeof count === 'number' ? `Run number ${String(count)}` : undefined} role="note" className="font-mono text-xs text-muted">
      {`[${count === null ? ' ' : String(count)}]`}
    </span>
  );
}

function Took({ usage }: { usage: Usage }) {
  const time = usage.seconds < 0.1 ? 'under 0.1 s' : `${usage.seconds.toFixed(1)} s`;
  return <p className="text-xs text-muted tabular-nums">{`${usage.gpu ? 'GPU' : 'CPU'}, ${time}`}</p>;
}

export function CodeStep({ cell, source, run, done, pythonReady, reply, onEdit, onRun, onStop, onAsk, onAdd, onRemove }: CodeStepProps) {
  const task = cell.kind === 'task' ? cell : null;
  const label = workTitle(cell);
  const shown = run !== undefined && run.outputs.length > 0;
  return (
    <section
      aria-label={label}
      data-cell={cell.id}
      className="group/cell relative rounded-lg bg-bg p-1.5 shadow-cell focus-within:shadow-cell-active motion-safe:transition-shadow"
    >
      <header className="flex items-center gap-3 py-1.5 pr-3 pl-1.5">
        <RunButton
          run={run}
          done={done}
          name={task === null ? 'Run' : 'Run and check'}
          onRun={() => {
            onRun(false);
          }}
          onStop={onStop}
        />
        <h3 className="min-w-0 flex-1 truncate text-base font-medium text-ink">{label}</h3>
        <div className={`flex ${quiet}`}>
          {isOwn(cell) || source === cell.source ? null : (
            <ConfirmButton
              size="sm"
              variant="ghost"
              title="Put back the starting code?"
              detail="Your code in this cell is removed."
              confirm="Put it back"
              danger
              onConfirm={() => {
                onEdit(cell.source);
              }}
            >
              Reset
            </ConfirmButton>
          )}
          {!isOwn(cell) ? null : source.trim() === '' ? (
            <Button size="sm" variant="ghost" onClick={onRemove}>
              Delete
            </Button>
          ) : (
            <ConfirmButton
              size="sm"
              variant="ghost"
              title="Delete this cell?"
              detail="The code in it is removed."
              confirm="Delete"
              danger
              onConfirm={onRemove}
            >
              Delete
            </ConfirmButton>
          )}
        </div>
        {task === null ? null : done ? (
          <span className="flex items-center gap-1.5 text-sm text-ok">
            <Icon name="check" size={14} />
            Done
          </span>
        ) : (
          <span className="rounded-pill bg-tint px-3 py-1 text-xs font-medium text-action">Your turn</span>
        )}
        <Count run={run} />
      </header>
      <div className="overflow-hidden rounded-[15px] bg-side">
        <CodeEditor label={`Code for ${label}`} value={source} onChange={onEdit} onRun={onRun} />
      </div>
      <div className="flex flex-col gap-4 px-4 pt-4 pb-3 empty:hidden">
        {run !== undefined && run.state !== 'finished' && !pythonReady ? (
          <p className="text-sm text-muted">Python is starting. Your code runs as soon as it is ready.</p>
        ) : null}
        {run?.state === 'running' && run.headway !== null ? <Loading headway={run.headway} /> : null}
        {shown ? (
          <div aria-label="Result" role="group" className="flex flex-col gap-4">
            <Result run={run} source={source} reply={reply} onAsk={onAsk} />
          </div>
        ) : null}
        {run?.state === 'finished' && run.usage !== null ? <Took usage={run.usage} /> : null}
        <Verdict cell={cell} run={run} done={done} />
        {task === null || done || task.hints.length === 0 ? null : <Hints hints={task.hints} />}
      </div>
      <div className={`absolute inset-x-0 -bottom-8 z-1 flex justify-center ${quiet} pointer-coarse:hidden`}>
        <button
          type="button"
          onClick={onAdd}
          aria-label={`Add a cell after ${label}`}
          className="flex h-7 items-center gap-1 rounded-pill bg-bg pr-3.5 pl-2.5 text-xs text-muted shadow-cell hover:text-ink"
        >
          <Icon name="plus" size={12} />
          Code
        </button>
      </div>
    </section>
  );
}

interface QuestionProps {
  cell: QuestionCell;
  answer: number | undefined;
  onAnswer: (option: number) => void;
}

export function Question({ cell, answer, onAnswer }: QuestionProps) {
  const chosen = answer === undefined ? undefined : cell.options[answer];
  return (
    <fieldset className="m-0 flex min-w-0 flex-col gap-3">
      <legend className="float-left text-lg font-medium tracking-tight text-ink">{cell.prompt}</legend>
      <div className="clear-both flex flex-col gap-2">
        {cell.options.map((option, place) => (
          <label
            key={option.text}
            className={`flex cursor-pointer items-center gap-3.5 rounded-box px-5 py-3.5 text-base text-text has-focus-visible:outline-2 has-focus-visible:outline-offset-2 has-focus-visible:outline-action ${
              answer === place ? 'bg-bg shadow-cell-active' : 'bg-side hover:bg-hover'
            }`}
          >
            <input
              type="radio"
              name={cell.id}
              checked={answer === place}
              onChange={() => {
                onAnswer(place);
              }}
              className="size-4 shrink-0 accent-action outline-none"
            />
            {option.text}
          </label>
        ))}
      </div>
      <div aria-live="polite" className="empty:hidden">
        {chosen === undefined ? null : (
          <div className={`rounded-box px-4 py-3 ${chosen.right ? 'bg-ok-bg' : 'bg-side'}`}>
            <Prose text={chosen.reply} />
          </div>
        )}
      </div>
    </fieldset>
  );
}
