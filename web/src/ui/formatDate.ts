const months = ['Jan', 'Feb', 'Mar', 'Apr', 'May', 'Jun', 'Jul', 'Aug', 'Sep', 'Oct', 'Nov', 'Dec'] as const;

const india = new Intl.DateTimeFormat('en-GB', {
  timeZone: 'Asia/Kolkata',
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
