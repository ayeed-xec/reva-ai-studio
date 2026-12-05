import type { Booking, BookingBoard, BookingPool, BookingState, LoanNote } from './api';

const clockFormat = new Intl.DateTimeFormat(undefined, { hour: '2-digit', minute: '2-digit', hourCycle: 'h23' });
const weekdayFormat = new Intl.DateTimeFormat(undefined, { weekday: 'long' });

export function clockTime(iso: string): string {
  return clockFormat.format(new Date(iso));
}

export function span(startsAt: string, endsAt: string): string {
  return `${clockTime(startsAt)} to ${clockTime(endsAt)}`;
}

export function weekday(iso: string): string {
  return weekdayFormat.format(new Date(iso));
}

export function dayLabel(date: string, index: number): string {
  if (index === 0) {
    return 'Today';
  }
  if (index === 1) {
    return 'Tomorrow';
  }
  return weekdayFormat.format(new Date(`${date}T12:00:00`));
}

export function duration(minutes: number): string {
  const hours = Math.floor(minutes / 60);
  const rest = minutes % 60;
  if (hours === 0) {
    return `${String(rest)} min`;
  }
  return rest === 0 ? `${String(hours)} h` : `${String(hours)} h ${String(rest)} min`;
}

export type ShareSizes = ReadonlyMap<string, number>;

export function sizesOf(board: BookingBoard): ShareSizes {
  return new Map(board.slices.map((slice) => [slice.id, slice.size_gb]));
}

export function shareName(sliceId: string | null, sizes?: ShareSizes): string {
  const size = sliceId === null ? undefined : sizes?.get(sliceId);
  const kind = size === undefined ? 'GPU share' : `GPU share (${String(size)} GB)`;
  return sliceId === null ? kind : `${sliceId} · ${kind}`;
}

export function slotSummary(booking: Booking, sizes?: ShareSizes): string {
  if (booking.starts_at === null || booking.ends_at === null) {
    return 'Waiting list for the next time that opens up';
  }
  return `${shareName(booking.slice_id, sizes)}, ${weekday(booking.starts_at)} ${span(booking.starts_at, booking.ends_at)}`;
}

export const stateLabels: Record<BookingState, string> = {
  standby: 'On the waiting list',
  confirmed: 'Booked',
  active: 'Running',
  completed: 'Completed',
  released: 'Given up: not started in time',
  cancelled: 'Cancelled',
  reclaimed: 'Ended: GPU sat idle',
};

export const poolNames: Record<BookingPool, string> = { student: 'student pool', researcher: 'research pool' };

export function borrowedNote(lender: BookingPool): string {
  return `Borrowed from the ${poolNames[lender]}, may be reclaimed with 5 minutes' notice`;
}

export function reclaimNotice(loan: LoanNote): string | null {
  if (loan.stops_at === null) {
    return null;
  }
  return `The ${poolNames[loan.lender_pool]} needs this GPU back. Your session stops at ${clockTime(loan.stops_at)}. Save your work before then.`;
}
