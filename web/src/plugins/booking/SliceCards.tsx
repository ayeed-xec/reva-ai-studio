import { Button } from '../../ui/Button';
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
    : `${holding.holder_name} · ${span(holding.starts_at, holding.ends_at)}`;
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
  return (
    <section
      aria-label={`${slice.id} · GPU share (${String(slice.size_gb)} GB)`}
      className="flex flex-col gap-2 rounded-box border border-line px-3 py-2.5"
    >
      <div className="flex items-start justify-between gap-2">
        <div>
          <h3 className="text-sm font-semibold text-ink">{`${slice.id} · GPU share (${String(slice.size_gb)} GB)`}</h3>
          <p className="text-xs text-muted">{slice.purpose}</p>
        </div>
        <div className="flex flex-wrap justify-end gap-1">
          {slice.checked || !compared ? null : <Pill tone="neutral">Not compared yet</Pill>}
          {slice.drift ? <Pill tone="err">Unbooked use</Pill> : null}
          <Pill tone={look.tone}>{look.label}</Pill>
        </div>
      </div>
      <p className="text-sm text-text">{occupant(slice)}</p>
      {holding === null ? null : (
        <div>
          <Button
            aria-label={`Stop and release ${slice.id}`}
            disabled={busy}
            onClick={() => {
              onRelease(holding.id);
            }}
          >
            Stop and release
          </Button>
        </div>
      )}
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
    <div className="grid grid-cols-[repeat(auto-fit,minmax(420px,1fr))] gap-4">
      {nodes.map((node) => (
        <Panel key={node} title={node}>
          <div className="grid grid-cols-[repeat(auto-fit,minmax(180px,1fr))] gap-3">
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
