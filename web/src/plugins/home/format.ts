import { STUDIO_TIME_ZONE } from '../../ui/formatDate';

const dayAndTime = new Intl.DateTimeFormat('en-GB', {
  timeZone: STUDIO_TIME_ZONE,
  weekday: 'short',
  day: 'numeric',
  month: 'short',
  hour: '2-digit',
  minute: '2-digit',
  hourCycle: 'h23',
});

export function when(at: string) {
  return dayAndTime.format(new Date(at));
}

export function plural(count: number, one: string, many: string) {
  return `${String(count)} ${count === 1 ? one : many}`;
}

export function hoursAndMinutes(minutes: number) {
  const hours = Math.floor(minutes / 60);
  const rest = minutes % 60;
  if (hours === 0) {
    return `${String(rest)} min`;
  }
  return rest === 0 ? `${String(hours)} h` : `${String(hours)} h ${String(rest)} min`;
}

const dayMs = 24 * 60 * 60 * 1000;

export type Urgency = 'late' | 'soon' | 'later';

export function urgencyOf(dueAt: string, now: number): Urgency {
  const left = new Date(dueAt).getTime() - now;
  if (left < 0) {
    return 'late';
  }
  return left < 2 * dayMs ? 'soon' : 'later';
}
