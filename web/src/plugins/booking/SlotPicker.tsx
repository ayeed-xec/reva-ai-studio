import type { BookingDay, BookingSlot } from './api';
import { dayLabel, span } from './format';

const cellLook: Record<BookingSlot['status'], string> = {
  free: 'border-line bg-bg text-ink hover:bg-hover',
  yours: 'border-info bg-info-bg text-info',
  full: 'border-line bg-side text-muted',
  past: 'border-line bg-side text-muted',
  in_progress: 'border-line bg-side text-muted',
};

function headline(slot: BookingSlot): string {
  switch (slot.status) {
    case 'free':
      return `${String(slot.free)} free`;
    case 'yours':
      return 'Yours';
    case 'full':
      return 'Full';
    case 'past':
      return 'Past';
    case 'in_progress':
      return 'In progress';
  }
}

interface SlotCellProps {
  slot: BookingSlot;
  day: string;
  sliceLabel: string;
  selected: boolean;
  onSelect: (startsAt: string) => void;
}

function SlotCell({ slot, day, sliceLabel, selected, onSelect }: SlotCellProps) {
  const look = selected ? 'border-action bg-tint text-ink' : cellLook[slot.status];
  return (
    <button
      type="button"
      aria-label={`${day} ${span(slot.starts_at, slot.ends_at)}: ${headline(slot)}`}
      aria-pressed={selected}
      disabled={slot.status !== 'free'}
      onClick={() => {
        onSelect(slot.starts_at);
      }}
      className={`w-full rounded-box border px-2.5 py-1.5 text-left disabled:cursor-not-allowed ${look}`}
    >
      <span className="block text-sm font-semibold">{headline(slot)}</span>
      <span className="block text-xs">{slot.status === 'free' ? sliceLabel : '—'}</span>
    </button>
  );
}

interface SlotPickerProps {
  days: readonly BookingDay[];
  sliceLabel: string;
  selected: string | null;
  onSelect: (startsAt: string) => void;
}

export function SlotPicker({ days, sliceLabel, selected, onSelect }: SlotPickerProps) {
  const times = days[0]?.slots ?? [];
  return (
    <div className="overflow-x-auto">
      <table className="w-full border-collapse text-sm">
        <caption className="sr-only">Slots you can book</caption>
        <thead>
          <tr>
            <th scope="col" className="px-2 py-2 text-left text-xs font-semibold text-muted">
              Time
            </th>
            {days.map((day, index) => (
              <th key={day.date} scope="col" className="px-2 py-2 text-left text-xs font-semibold text-muted">
                {dayLabel(day.date, index)}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {times.map((time, row) => (
            <tr key={time.starts_at}>
              <th scope="row" className="whitespace-nowrap px-2 py-1 text-left font-mono text-xs text-muted">
                {span(time.starts_at, time.ends_at)}
              </th>
              {days.map((day, index) => {
                const slot = day.slots.at(row);
                return (
                  <td key={day.date} className="px-1 py-1">
                    {slot === undefined ? null : (
                      <SlotCell
                        slot={slot}
                        day={dayLabel(day.date, index)}
                        sliceLabel={sliceLabel}
                        selected={slot.starts_at === selected}
                        onSelect={onSelect}
                      />
                    )}
                  </td>
                );
              })}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
