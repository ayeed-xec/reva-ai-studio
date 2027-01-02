import type { ReactNode } from 'react';
import { Spinner } from '../../../ui/Button';
import { Icon, type IconName } from '../../../ui/Icon';
import type { PythonState } from './useStory';

const pythonLabels: Record<PythonState, string> = {
  starting: 'Starting Python',
  ready: 'Python 3',
  failed: 'Python is not running',
};

const key =
  'flex h-10 min-w-10 items-center justify-center gap-2 rounded-pill px-2.5 text-sm font-medium whitespace-nowrap text-bg/80 hover:bg-bg/12 hover:text-bg focus-visible:outline-bg disabled:pointer-events-none disabled:text-bg/30 aria-pressed:bg-bg/16 aria-pressed:text-bg';

interface KeyProps {
  icon: IconName;
  name: string;
  hint?: string;
  pressed?: boolean;
  disabled?: boolean;
  onPress: () => void;
  children?: ReactNode;
}

export function Key({ icon, name, hint = name, pressed, disabled = false, onPress, children }: KeyProps) {
  return (
    <button type="button" aria-label={name} aria-pressed={pressed} title={hint} disabled={disabled} className={key} onClick={onPress}>
      <Icon name={icon} />
      {children}
    </button>
  );
}

export function DockBar({ children }: { children: ReactNode }) {
  return (
    <div className="pointer-events-none absolute inset-x-0 bottom-5 z-8 flex justify-center px-3">
      <div role="toolbar" aria-label="Notebook" className="pointer-events-auto flex items-center gap-0.5 rounded-pill bg-ink p-1.5 shadow-dock">
        {children}
      </div>
    </div>
  );
}

interface RunAllKeyProps {
  busy: boolean;
  disabled: boolean;
  hint: string;
  onPress: () => void;
}

export function RunAllKey({ busy, disabled, hint, onPress }: RunAllKeyProps) {
  return (
    <button
      type="button"
      title={hint}
      aria-busy={busy}
      className="flex h-10 items-center gap-2 rounded-pill bg-button pr-5 pl-4 text-sm font-medium whitespace-nowrap text-bg hover:bg-action focus-visible:outline-bg disabled:pointer-events-none disabled:bg-bg/12 disabled:text-bg/50"
      disabled={disabled}
      onClick={onPress}
    >
      {busy ? <Spinner className="size-4" /> : <Icon name="run" size={16} />}
      Run all
    </button>
  );
}

export function PythonLine({ python }: { python: PythonState }) {
  return (
    <span role="status" className="flex items-center gap-2 px-2.5 text-sm whitespace-nowrap text-bg/60 max-sm:px-1.5">
      {python === 'starting' ? (
        <Spinner className="size-3" />
      ) : (
        <span aria-hidden="true" className={`size-2 rounded-pill ${python === 'ready' ? 'bg-live' : 'bg-brand'}`} />
      )}
      <span className="max-sm:sr-only">{pythonLabels[python]}</span>
    </span>
  );
}

interface DockProps {
  python: PythonState;
  busy: boolean;
  data: boolean | null;
  onData: () => void;
  onAdd: () => void;
  onRunAll: (() => void) | null;
  onRestart: () => void;
  onBack: (() => void) | null;
  onNext: (() => void) | null;
}

export function Dock({ python, busy, data, onData, onAdd, onRunAll, onRestart, onBack, onNext }: DockProps) {
  return (
    <DockBar>
      <Key
        icon="back"
        name="Previous part"
        disabled={onBack === null}
        onPress={() => {
          onBack?.();
        }}
      />
      <RunAllKey
        busy={busy}
        disabled={onRunAll === null}
        hint="Run every cell in this part"
        onPress={() => {
          onRunAll?.();
        }}
      />
      <Key icon="plus" name="Add a code cell" onPress={onAdd}>
        <span className="max-sm:hidden">Code</span>
      </Key>
      <Key icon="restart" name="Restart" hint="Clear Python's memory and start again" onPress={onRestart} />
      {data === null ? null : (
        <Key icon="dataset" name="Data" hint="Show the files and columns" pressed={data} onPress={onData}>
          <span className="max-sm:hidden">Data</span>
        </Key>
      )}
      <PythonLine python={python} />
      <Key
        icon="next"
        name="Next part"
        disabled={onNext === null}
        onPress={() => {
          onNext?.();
        }}
      />
    </DockBar>
  );
}
