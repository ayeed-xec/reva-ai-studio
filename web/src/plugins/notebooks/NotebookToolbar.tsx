import { useEffect, useState, type RefObject } from 'react';
import { Button } from '../../ui/Button';
import { Dialog } from '../../ui/Dialog';
import { MenuButton } from '../../ui/Menu';
import { goToCell, headings, run, saveState, type Heading, type SaveState } from './jupyter';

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

const COMMANDS = [
  { label: 'Run cell', command: 'notebook:run-cell-and-select-next' },
  { label: 'Run all', command: 'notebook:run-all-cells' },
  { label: 'Interrupt', command: 'notebook:interrupt-kernel' },
  { label: 'Restart', command: 'notebook:restart-kernel' },
  { label: '+ Code', command: 'reva:add-code-cell' },
  { label: '+ Text', command: 'reva:add-text-cell' },
] as const;

interface CommandBarProps {
  frame: RefObject<HTMLIFrameElement | null>;
  disabled: boolean;
  onSave: () => void;
  onDownload: (as: 'ipynb' | 'py') => void;
  onShortcuts: () => void;
}

export function CommandBar({ frame, disabled, onSave, onDownload, onShortcuts }: CommandBarProps) {
  return (
    <div role="toolbar" aria-label="Notebook" className="flex flex-wrap items-center gap-1.5">
      {COMMANDS.map(({ label, command }) => (
        <Button
          key={command}
          disabled={disabled}
          onClick={() => {
            void run(frame.current, command).catch(() => false);
          }}
        >
          {label}
        </Button>
      ))}
      <span aria-hidden="true" className="mx-1 h-5 w-px bg-line" />
      <MenuButton
        label="More"
        accessibleName="More notebook actions"
        disabled={disabled}
        align="start"
        items={[
          { label: 'Save', onSelect: onSave },
          {
            label: 'Download .ipynb',
            onSelect: () => {
              onDownload('ipynb');
            },
          },
          {
            label: 'Download .py',
            onSelect: () => {
              onDownload('py');
            },
          },
        ]}
      />
      <Button variant="ghost" onClick={onShortcuts} aria-label="Keyboard shortcuts">
        Shortcuts
      </Button>
    </div>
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
