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
    <ul aria-label="GPU shares now" className="flex flex-col divide-y divide-line/70">
      {slices.map((slice) => (
        <li key={slice.id} className="flex items-center justify-between gap-4 py-3 first:pt-0 last:pb-0">
          <div className="flex min-w-0 flex-col gap-0.5">
            <p className="text-sm font-medium text-ink">{`GPU share ${slice.id} (${String(slice.size_gb)} GB)`}</p>
            <p className="text-xs text-muted">{slice.purpose}</p>
          </div>
          <Pill tone={looks[slice.status].tone}>{looks[slice.status].label}</Pill>
        </li>
      ))}
    </ul>
  );
}
