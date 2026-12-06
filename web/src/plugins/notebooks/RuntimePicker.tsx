import { useId } from 'react';
import type { NotebookRuntime, RuntimeOffer } from './api';

function shares(sizes: readonly number[]): string {
  return sizes.length === 0 ? 'class GPU share' : `${sizes.map((size) => `${String(size)} GB`).join(' or ')} class share`;
}

export function runtimeName(runtime: NotebookRuntime, offer: RuntimeOffer): string {
  return runtime === 'gpu' ? `GPU pool (${shares(offer.sizes_gb)})` : 'This browser (CPU)';
}

export function minutesLine(offer: RuntimeOffer): string {
  return `${String(offer.minutes_left)} of ${String(offer.minutes_per_day)} GPU minutes left today. They reset at midnight.`;
}

interface RuntimePickerProps {
  offer: RuntimeOffer;
  value: NotebookRuntime;
  onChange: (runtime: NotebookRuntime) => void;
  disabled: boolean;
}

export function RuntimePicker({ offer, value, onChange, disabled }: RuntimePickerProps) {
  const name = useId();
  const options: { runtime: NotebookRuntime; closed: boolean; detail: string }[] = [
    { runtime: 'browser', closed: false, detail: 'Runs on your computer. Nothing to install; no PyTorch.' },
    {
      runtime: 'gpu',
      closed: !offer.gpu_open,
      detail: offer.gpu_closed_because ?? minutesLine(offer),
    },
  ];
  return (
    <fieldset className="m-0 flex flex-col gap-2 rounded-box border border-line bg-bg p-3" disabled={disabled}>
      <legend className="px-1 text-sm font-semibold text-ink">Where should this notebook run?</legend>
      <div className="grid gap-2 sm:grid-cols-2">
        {options.map((option) => (
          <label
            key={option.runtime}
            className={`relative flex flex-col gap-0.5 rounded-box border px-3 py-2 ${
              option.closed ? 'cursor-not-allowed border-line bg-side' : 'cursor-pointer border-line-strong hover:bg-hover'
            } has-[:checked]:border-action has-[:checked]:bg-tint has-[:focus-visible]:outline-2 has-[:focus-visible]:outline-offset-2 has-[:focus-visible]:outline-action`}
          >
            <span className="flex items-center gap-2">
              <input
                type="radio"
                name={name}
                value={option.runtime}
                checked={value === option.runtime}
                disabled={option.closed}
                aria-labelledby={`${name}-${option.runtime}-title`}
                aria-describedby={`${name}-${option.runtime}-detail`}
                onChange={() => {
                  onChange(option.runtime);
                }}
                className="accent-action"
              />
              <span
                id={`${name}-${option.runtime}-title`}
                className={`text-sm font-medium ${option.closed ? 'text-muted' : 'text-ink'}`}
              >
                {runtimeName(option.runtime, offer)}
              </span>
            </span>
            <span id={`${name}-${option.runtime}-detail`} className="pl-6 text-xs text-muted">
              {option.detail}
            </span>
          </label>
        ))}
      </div>
    </fieldset>
  );
}
