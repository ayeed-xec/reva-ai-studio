import { ConfirmButton } from '../../ui/Dialog';
import { Panel } from '../../ui/Panel';
import { Pill, type PillTone } from '../../ui/Pill';
import type { AllocatedSlice } from './api';
import { span } from './format';

function standing(slice: AllocatedSlice): { label: string; tone: PillTone } {
  const state = slice.holding?.state;
  if (state === 'active') {
    return { label: 'In use', tone: 'warn' };
  }
  if (state === 'confirmed') {
    return { label: 'Booked', tone: 'info' };
  }
  return slice.bookable ? { label: 'Free', tone: 'ok' } : { label: 'Shared service', tone: 'neutral' };
}

function occupant(slice: AllocatedSlice): string {
  const holding = slice.holding;
  if (holding === null) {
    return slice.bookable ? 'Available to book' : 'Not bookable';
  }
  return holding.starts_at === null || holding.ends_at === null
    ? holding.holder_name
    : `${holding.holder_name}, ${span(holding.starts_at, holding.ends_at)}`;
}

interface SliceCardProps {
  slice: AllocatedSlice;
  compared: boolean;
  busy: boolean;
  onRelease: (id: string) => void;
}

function SliceCard({ slice, compared, busy, onRelease }: SliceCardProps) {
  const look = standing(slice);
  const holding = slice.holding;
  const name = `GPU share ${slice.id} (${String(slice.size_gb)} GB)`;
  return (
    <section
      aria-label={name}
      className="flex flex-wrap items-center justify-between gap-x-4 gap-y-3 py-4 first:pt-0 last:pb-0"
    >
      <div className="flex min-w-0 flex-col gap-0.5">
        <h3 className="text-base font-medium text-ink">{name}</h3>
        <p className="text-sm text-text">{occupant(slice)}</p>
        <p className="text-xs text-muted">{slice.purpose}</p>
      </div>
      <div className="flex flex-wrap items-center gap-2">
        {slice.checked || !compared ? null : <Pill tone="neutral">Not compared yet</Pill>}
        {slice.drift ? <Pill tone="err">Unbooked use</Pill> : null}
        <Pill tone={look.tone}>{look.label}</Pill>
        {holding === null ? null : (
          <ConfirmButton
            size="sm"
            title={`Stop and release ${name}?`}
            detail="A running session stops now, and the GPU share becomes free for others."
            confirm="Stop and release it"
            danger
            aria-label={`Stop and release ${slice.id}`}
            disabled={busy}
            onConfirm={() => {
              onRelease(holding.id);
            }}
          >
            Stop and release
          </ConfirmButton>
        )}
      </div>
    </section>
  );
}

interface SliceCardsProps {
  slices: readonly AllocatedSlice[];
  compared: boolean;
  busy: boolean;
  onRelease: (id: string) => void;
}

export function SliceCards({ slices, compared, busy, onRelease }: SliceCardsProps) {
  const nodes = [...new Set(slices.map((slice) => slice.node))];
  return (
    <div className="grid items-start gap-6 lg:grid-cols-2">
      {nodes.map((node) => (
        <Panel key={node} title={node}>
          <div className="flex flex-col divide-y divide-line/70">
            {slices
              .filter((slice) => slice.node === node)
              .map((slice) => (
                <SliceCard key={slice.id} slice={slice} compared={compared} busy={busy} onRelease={onRelease} />
              ))}
          </div>
        </Panel>
      ))}
    </div>
  );
}
