import { Pill, type PillTone } from '../../ui/Pill';
import type { SliceNow } from './api';

const looks: Record<SliceNow['status'], { label: string; tone: PillTone }> = {
  free: { label: 'Free', tone: 'ok' },
  booked: { label: 'Booked', tone: 'info' },
  in_use: { label: 'In use', tone: 'warn' },
  not_bookable: { label: 'Shared service', tone: 'neutral' },
};

export function SlicesNow({ slices }: { slices: readonly SliceNow[] }) {
  return (
    <ul aria-label="GPU shares now" className="grid grid-cols-[repeat(auto-fit,minmax(200px,1fr))] gap-3">
      {slices.map((slice) => (
        <li key={slice.id} className="flex items-start justify-between gap-2 rounded-box border border-line px-3 py-2.5">
          <div>
            <p className="text-sm font-semibold text-ink">{`${slice.id} · GPU share (${String(slice.size_gb)} GB)`}</p>
            <p className="text-xs text-muted">{slice.purpose}</p>
          </div>
          <Pill tone={looks[slice.status].tone}>{looks[slice.status].label}</Pill>
        </li>
      ))}
    </ul>
  );
}
