export const STUDIO_TIME_ZONE = 'Asia/Kolkata';

const months = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'] as const;

const india = new Intl.DateTimeFormat('en-GB', {
  timeZone: STUDIO_TIME_ZONE,
  year: 'numeric',
  month: 'numeric',
  day: 'numeric',
  hour: '2-digit',
  minute: '2-digit',
  hourCycle: 'h23',
});

type Moment = string | number | Date;

function partsOf(at: Moment) {
  const parts = new Map(india.formatToParts(new Date(at)).map((part) => [part.type, part.value]));
  const part = (name: Intl.DateTimeFormatPartTypes) => parts.get(name) ?? '';
  return {
    day: String(Number(part('day'))),
    month: months[Number(part('month')) - 1] ?? '',
    year: part('year'),
    hour: part('hour'),
    minute: part('minute'),
  };
}

export function formatDate(at: Moment): string {
  const { day, month, year } = partsOf(at);
  return `${day} ${month} ${year}`;
}

export function formatDateTime(at: Moment): string {
  const { day, month, year, hour, minute } = partsOf(at);
  return `${day} ${month} ${year}, ${hour}:${minute}`;
}

export function formatClock(at: Moment): string {
  const { hour, minute } = partsOf(at);
  return `${hour}:${minute}`;
}

const STUDIO_OFFSET_MS = 330 * 60 * 1000;

export function toStudioInput(at: Moment): string {
  return new Date(new Date(at).getTime() + STUDIO_OFFSET_MS).toISOString().slice(0, 16);
}

export function fromStudioInput(value: string): string {
  return new Date(`${value.slice(0, 16)}:00+05:30`).toISOString();
}

const studioDay = new Intl.DateTimeFormat('en-CA', { timeZone: STUDIO_TIME_ZONE });

export function studioDate(at: Moment): string {
  return studioDay.format(new Date(at));
}

export function studioDayAfter(date: string, days: number): string {
  const [year, month, day] = date.split('-').map(Number);
  return new Date(Date.UTC(year ?? 1970, (month ?? 1) - 1, (day ?? 1) + days)).toISOString().slice(0, 10);
}

export function browserTimeZone(): string {
  return new Intl.DateTimeFormat().resolvedOptions().timeZone;
}

export function clearZoneLabel(raw: string | undefined, zone: string = STUDIO_TIME_ZONE): string {
  const place = (zone.split('/').at(-1) ?? zone).replaceAll('_', ' ');
  if (raw === undefined || raw === '') {
    return `${place} time`;
  }
  if (/^(GMT|UTC)([+-]|$)/.test(raw)) {
    return `${place} time (${raw})`;
  }
  return raw;
}

export function studioZoneLabel(at: Moment): string {
  const zone = new Intl.DateTimeFormat('en-IN', { timeZone: STUDIO_TIME_ZONE, timeZoneName: 'short' })
    .formatToParts(new Date(at))
    .find((part) => part.type === 'timeZoneName');
  return clearZoneLabel(zone?.value);
}
