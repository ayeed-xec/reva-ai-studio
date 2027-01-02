import { formatDate, formatDateTime, studioDate, studioDayAfter } from '../../ui/formatDate';

type Moment = string | number | Date;

const weekdays = ['Sun', 'Mon', 'Tue', 'Wed', 'Thu', 'Fri', 'Sat'] as const;

export function clock(at: Moment): string {
  return formatDateTime(at).slice(-5);
}

export function clockRange(from: Moment, to: Moment): string {
  return `${clock(from)} to ${clock(to)}`;
}

export function span(from: Moment, to: Moment): string {
  return studioDate(from) === studioDate(to)
    ? `${formatDate(from)}, ${clockRange(from, to)}`
    : `${formatDateTime(from)} to ${formatDateTime(to)}`;
}

export function dayStart(day: string): Date {
  return new Date(`${day}T00:00:00+05:30`);
}

function weekdayOf(day: string): number {
  return new Date(`${day}T00:00:00Z`).getUTCDay();
}

export function weekdayName(day: string): string {
  return weekdays[weekdayOf(day)] ?? '';
}

export function shortDay(day: string): string {
  return formatDate(dayStart(day)).split(' ').slice(0, 2).join(' ');
}

export function mondayOf(at: Moment): string {
  const today = studioDate(at);
  return studioDayAfter(today, -((weekdayOf(today) + 6) % 7));
}

export function weekRange(monday: string): string {
  return `${shortDay(monday)} to ${formatDate(dayStart(studioDayAfter(monday, 6)))}`;
}
