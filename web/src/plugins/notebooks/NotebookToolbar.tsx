import { useEffect, useState, type RefObject } from 'react';
import { Button } from '../../ui/Button';
import { Dialog } from '../../ui/Dialog';
import type { MachineChoice } from './api';
import { goToCell, headings, run, saveState, type Heading, type SaveState } from './jupyter';
import { Cells } from './story/ComputeChip';
import { DockBar, Key, PythonLine, RunAllKey } from './story/Dock';
import type { PythonState } from './story/useStory';

const WATCH_MS = 1000;

export function savedLine(state: SaveState | null, now: number): string {
  if (state === null) {
    return 'Opening…';
  }
  if (state.dirty) {
    return 'Unsaved changes';
  }
  if (state.savedAt === null) {
    return 'Not saved yet';
  }
  const seconds = Math.max(0, Math.round((now - Date.parse(state.savedAt)) / 1000));
  if (seconds < 5) {
    return 'Saved just now';
  }
  if (seconds < 60) {
    return `Saved ${String(seconds)} s ago`;
  }
  return `Saved ${String(Math.round(seconds / 60))} min ago`;
}

export function useSaveWatch(frame: RefObject<HTMLIFrameElement | null>, active: boolean): string {
  const [line, setLine] = useState('Opening…');
  useEffect(() => {
    if (!active) {
      return undefined;
    }
    const watch = window.setInterval(() => {
      setLine(savedLine(saveState(frame.current), Date.now()));
    }, WATCH_MS);
    return () => {
      window.clearInterval(watch);
    };
  }, [frame, active]);
  return line;
}

interface MachineChipProps {
  choice: MachineChoice;
  busy: boolean;
  onPress: () => void;
}

export function MachineChip({ choice, busy, onPress }: MachineChipProps) {
  const gpu = choice.kind === 'gpu';
  const name = gpu ? (choice.gpu_gb === null ? 'GPU' : `GPU, ${String(choice.gpu_gb)} GB`) : 'CPU';
  return (
    <button
      type="button"
      aria-haspopup="dialog"
      aria-label={`Machine: ${name}`}
      title="Change machine"
      onClick={onPress}
      className="hidden h-9 items-center gap-2.5 rounded-pill bg-side pr-4 pl-3 text-sm font-medium whitespace-nowrap text-ink tabular-nums hover:bg-hover sm:flex"
    >
      <Cells gpu={gpu} busy={busy} />
      {name}
    </button>
  );
}

interface NotebookDockProps {
  frame: RefObject<HTMLIFrameElement | null>;
  python: PythonState;
  busy: boolean;
  panel: boolean;
  onPanel: () => void;
}

export function NotebookDock({ frame, python, busy, panel, onPanel }: NotebookDockProps) {
  const send = (command: string) => () => {
    void run(frame.current, command).catch(() => false);
  };
  const off = python !== 'ready';
  return (
    <DockBar>
      <RunAllKey busy={busy} disabled={off} hint="Run every cell" onPress={send('notebook:run-all-cells')} />
      <Key icon="plus" name="Add a code cell" disabled={off} onPress={send('reva:add-code-cell')}>
        <span className="max-sm:hidden">Code</span>
      </Key>
      <Key icon="compose" name="Add a text cell" disabled={off} onPress={send('reva:add-text-cell')}>
        <span className="max-sm:hidden">Text</span>
      </Key>
      <Key icon="stop" name="Stop" hint="Stop the cell that is running" disabled={!busy} onPress={send('notebook:interrupt-kernel')} />
      <Key
        icon="restart"
        name="Restart"
        hint="Clear Python's memory and start again"
        disabled={python === 'starting'}
        onPress={send('notebook:restart-kernel')}
      />
      <Key icon="flask" name="Lab panel" hint="Show the lab, its data and Ask AI" pressed={panel} onPress={onPanel}>
        <span className="max-sm:hidden">Lab</span>
      </Key>
      <PythonLine python={python} />
    </DockBar>
  );
}

export function ContentsPanel({ frame }: { frame: RefObject<HTMLIFrameElement | null> }) {
  const [found, setFound] = useState<Heading[]>([]);
  useEffect(() => {
    const read = () => {
      setFound(headings(frame.current));
    };
    read();
    const watch = window.setInterval(read, 2 * WATCH_MS);
    return () => {
      window.clearInterval(watch);
    };
  }, [frame]);
  if (found.length === 0) {
    return <p className="text-sm text-muted">Headings in your text cells, such as ## Load the data, appear here.</p>;
  }
  const top = Math.min(...found.map((heading) => heading.level));
  return (
    <nav aria-label="Table of contents">
      <ul className="m-0 flex list-none flex-col gap-0.5 p-0">
        {found.map((heading) => (
          <li key={`${String(heading.cell)}-${heading.text}`} className={INDENTS[heading.level - top] ?? 'pl-15'}>
            <button
              type="button"
              onClick={() => {
                goToCell(frame.current, heading.cell);
              }}
              className="w-full rounded-box px-2 py-1 text-left text-sm text-text hover:bg-hover hover:text-ink focus-visible:outline-2 focus-visible:outline-action"
            >
              {heading.text}
            </button>
          </li>
        ))}
      </ul>
    </nav>
  );
}

const INDENTS = ['pl-0', 'pl-3', 'pl-6', 'pl-9', 'pl-12', 'pl-15'] as const;

const SHORTCUTS: readonly (readonly [string, string])[] = [
  ['Shift + Enter', 'Run the cell and move to the next one'],
  ['Ctrl + Enter', 'Run the cell and stay on it'],
  ['Alt + Enter', 'Run the cell and add a new one below'],
  ['Esc', 'Stop editing the cell'],
  ['Enter', 'Edit the selected cell'],
  ['A / B', 'Add a cell above / below (when not editing)'],
  ['D, D', 'Delete the selected cell (when not editing)'],
  ['M / Y', 'Make the cell text / code (when not editing)'],
  ['Z', 'Bring back the last deleted cell'],
  ['Ctrl + S', 'Save the notebook'],
  ['Ctrl + /', 'Comment or uncomment the selected lines'],
  ['Tab', 'Complete a name while typing code'],
];

export function ShortcutsDialog({ onClose }: { onClose: () => void }) {
  return (
    <Dialog title="Keyboard shortcuts" onClose={onClose}>
      <p className="text-sm text-muted">On a Mac, use Cmd in place of Ctrl.</p>
      <table className="w-full border-collapse text-sm">
        <caption className="sr-only">Notebook keyboard shortcuts</caption>
        <tbody>
          {SHORTCUTS.map(([keys, what]) => (
            <tr key={keys} className="border-t border-line">
              <th scope="row" className="whitespace-nowrap py-1.5 pr-4 text-left align-top font-mono text-xs font-medium text-ink">
                {keys}
              </th>
              <td className="py-1.5 text-text">{what}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <div className="flex justify-end">
        <Button variant="primary" onClick={onClose}>
          Close
        </Button>
      </div>
    </Dialog>
  );
}
