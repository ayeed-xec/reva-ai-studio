import { useId, useState, type ReactNode } from 'react';
import { Button } from '../../ui/Button';
import { Dialog } from '../../ui/Dialog';
import { Pill } from '../../ui/Pill';
import type { Machine, MachineChoice, RuntimeOffer } from './api';

export function sameMachine(machine: Machine, choice: MachineChoice): boolean {
  return machine.kind === choice.kind && (choice.kind !== 'gpu' || machine.gpu_gb === choice.gpu_gb);
}

export function minutesLine(offer: RuntimeOffer): string {
  return `${String(offer.minutes_left)} of ${String(offer.minutes_per_day)} GPU minutes left today. They reset at midnight.`;
}

const storageKey = (lab: string) => `reva.notebook.machine.${lab}`;

function remembered(lab: string): MachineChoice | null {
  try {
    const saved: unknown = JSON.parse(window.localStorage.getItem(storageKey(lab)) ?? 'null');
    if (typeof saved === 'object' && saved !== null && 'kind' in saved) {
      const choice = saved as MachineChoice;
      return { kind: choice.kind, gpu_gb: typeof choice.gpu_gb === 'number' ? choice.gpu_gb : null };
    }
  } catch {
    return null;
  }
  return null;
}

export function remember(lab: string, choice: MachineChoice): void {
  try {
    window.localStorage.setItem(storageKey(lab), JSON.stringify(choice));
  } catch {
    return;
  }
}

export function startingMachine(lab: string, offer: RuntimeOffer): MachineChoice {
  const saved = remembered(lab);
  const open = offer.machines.filter((machine) => machine.open);
  const kept = saved === null ? undefined : open.find((machine) => sameMachine(machine, saved));
  const fallback = open.find((machine) => machine.kind === (offer.lab_allows === 'server' ? 'cpu_server' : 'browser'));
  const machine = kept ?? fallback ?? open.at(0);
  return machine === undefined ? { kind: 'browser', gpu_gb: null } : { kind: machine.kind, gpu_gb: machine.gpu_gb };
}

export function machineName(offer: RuntimeOffer, choice: MachineChoice): string {
  return offer.machines.find((machine) => sameMachine(machine, choice))?.name ?? 'CPU (runs in your browser)';
}

interface MachineDialogProps {
  offer: RuntimeOffer;
  value: MachineChoice;
  running: boolean;
  onChoose: (choice: MachineChoice) => void;
  onClose: () => void;
  extra?: ReactNode;
}

export function MachineDialog({ offer, value, running, onChoose, onClose, extra }: MachineDialogProps) {
  const name = useId();
  const [picked, setPicked] = useState<MachineChoice>(value);
  const changed = !(picked.kind === value.kind && picked.gpu_gb === value.gpu_gb);
  const hasGpu = offer.machines.some((machine) => machine.kind === 'gpu' && machine.open);
  return (
    <Dialog title="Change machine" onClose={onClose}>
      <fieldset className="m-0 flex flex-col gap-2 border-0 p-0">
        <legend className="mb-2 text-sm text-text">
          Choose where this notebook runs.{' '}
          {offer.lab_allows === 'either' ? null : 'Your faculty chose the machine for this lab.'}
        </legend>
        {offer.machines.map((machine, index) => {
          const id = `${name}-${String(index)}`;
          const checked = sameMachine(machine, picked);
          return (
            <label
              key={id}
              className={`flex items-start gap-3 rounded-box border px-3 py-2 ${
                machine.open ? 'cursor-pointer border-line-strong hover:bg-hover' : 'cursor-not-allowed border-line bg-side'
              } has-[:checked]:border-action has-[:checked]:bg-tint has-[:focus-visible]:outline-2 has-[:focus-visible]:outline-offset-2 has-[:focus-visible]:outline-action`}
            >
              <input
                type="radio"
                name={name}
                checked={checked}
                disabled={!machine.open}
                aria-labelledby={`${id}-name`}
                aria-describedby={`${id}-detail`}
                onChange={() => {
                  setPicked({ kind: machine.kind, gpu_gb: machine.gpu_gb });
                }}
                className="mt-1 accent-action"
              />
              <span className="flex min-w-0 flex-1 flex-col gap-0.5">
                <span className="flex flex-wrap items-center gap-2">
                  <span id={`${id}-name`} className={`text-sm font-medium ${machine.open ? 'text-ink' : 'text-muted'}`}>
                    {machine.name}
                  </span>
                  {machine.free === null ? null : (
                    <Pill tone={machine.free ? 'ok' : 'neutral'}>{machine.free ? 'Free now' : 'Busy'}</Pill>
                  )}
                </span>
                <span id={`${id}-detail`} className="text-xs text-muted">
                  {machine.closed_because === null ? machine.detail : `${machine.detail} ${machine.closed_because}`}
                </span>
              </span>
            </label>
          );
        })}
      </fieldset>
      {offer.minutes_per_day > 0 && offer.lab_allows === 'either' ? (
        <p className="mt-3 text-sm text-muted">{minutesLine(offer)}</p>
      ) : null}
      {extra}
      {running && changed ? (
        <p className="mt-2 text-sm text-text">Your notebook restarts on the new machine. Save first; unsaved changes are lost.</p>
      ) : null}
      <div className="mt-4 flex justify-end gap-2">
        <Button onClick={onClose}>Cancel</Button>
        <Button
          variant="primary"
          disabled={!changed && running}
          onClick={() => {
            onChoose(picked);
          }}
        >
          {running ? 'Switch machine' : hasGpu || changed ? 'Use this machine' : 'Done'}
        </Button>
      </div>
    </Dialog>
  );
}
