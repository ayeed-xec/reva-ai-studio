import { Icon } from '../../ui/Icon';
import { Pill, type PillTone } from '../../ui/Pill';
import { formatDate, studioDate } from '../../ui/formatDate';
import { areaName, type AuditEntry } from './api';
import { formatClock, personName } from './people';

function result(status: number | null): { label: string; tone: PillTone } {
  if (status === null) {
    return { label: 'No answer recorded', tone: 'neutral' };
  }
  if (status < 400) {
    return { label: 'Done', tone: 'ok' };
  }
  if (status < 500) {
    return { label: 'Refused', tone: 'warn' };
  }
  return { label: 'Failed', tone: 'err' };
}

interface Day {
  date: string;
  entries: AuditEntry[];
}

function daysOf(entries: readonly AuditEntry[]): Day[] {
  const days: Day[] = [];
  for (const entry of entries) {
    const date = studioDate(entry.at);
    const day = days.at(-1);
    if (day?.date === date) {
      day.entries.push(entry);
    } else {
      days.push({ date, entries: [entry] });
    }
  }
  return days;
}

function Technical({ entry }: { entry: AuditEntry }) {
  const facts = [
    { name: 'Request', value: `${entry.method} ${entry.path}` },
    { name: 'Status code', value: entry.status === null ? 'None' : String(entry.status) },
    { name: 'Request ID', value: entry.request_id },
  ];
  return (
    <dl className="mx-6 mt-3 mb-4 grid gap-x-6 gap-y-1 rounded-box bg-side px-4 py-3 text-xs sm:ml-24 sm:grid-cols-[6rem_minmax(0,1fr)]">
      {facts.map((fact) => (
        <div key={fact.name} className="contents">
          <dt className="text-muted">{fact.name}</dt>
          <dd className="font-mono break-all text-text">{fact.value}</dd>
        </div>
      ))}
    </dl>
  );
}

function Entry({ entry }: { entry: AuditEntry }) {
  const { label, tone } = result(entry.status);
  const who = entry.actor === null ? 'Not signed in' : personName(entry.actor);
  return (
    <li>
      <details className="group">
        <summary className="flex cursor-pointer list-none items-center gap-4 px-6 py-3.5 hover:bg-side">
          <span className="w-10 shrink-0 self-start pt-0.5 font-mono text-sm text-muted tabular-nums">
            {formatClock(entry.at)}
          </span>
          <span className="mr-auto flex min-w-0 flex-col gap-0.5">
            <span className="text-base text-ink">
              {entry.target === null ? entry.summary : `${entry.summary} (for ${personName(entry.target)})`}
            </span>
            <span className="text-sm text-muted">{who}</span>
            <span className="text-sm text-muted md:hidden">{areaName(entry.plugin)}</span>
          </span>
          <span className="hidden w-52 shrink-0 text-sm text-muted md:block">{areaName(entry.plugin)}</span>
          <span className="flex shrink-0 justify-end md:w-36">
            {tone === 'ok' ? <span className="text-sm text-muted">{label}</span> : <Pill tone={tone}>{label}</Pill>}
          </span>
          <span className="shrink-0 text-muted group-open:rotate-180">
            <Icon name="down" size={14} />
          </span>
        </summary>
        <Technical entry={entry} />
      </details>
    </li>
  );
}

export function AuditTimeline({ entries }: { entries: readonly AuditEntry[] }) {
  return (
    <section aria-label="Audit log entries" className="flex flex-col gap-8">
      {daysOf(entries).map((day) => (
        <div key={day.date} className="flex flex-col gap-3">
          <h2 className="text-md font-medium tracking-tight text-ink">{formatDate(`${day.date}T12:00:00+05:30`)}</h2>
          <ul className="divide-y divide-line/70 overflow-hidden rounded-lg bg-bg shadow-cell">
            {day.entries.map((entry) => (
              <Entry key={entry.id} entry={entry} />
            ))}
          </ul>
        </div>
      ))}
    </section>
  );
}
