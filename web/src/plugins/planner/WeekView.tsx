import { useState } from 'react';
import { Button } from '../../ui/Button';
import { studioDate, studioDayAfter } from '../../ui/formatDate';
import { kindLabels, stateLabels, type Reservation } from './api';
import { clock, clockRange, dayStart, shortDay, weekdayName } from './moments';

const marks: Record<Reservation['kind'], string> = {
  lab: 'bg-action',
  catch_up: 'bg-brand',
  practice: 'bg-info',
  personal: 'bg-ok',
  block: 'bg-muted',
};

function covers(item: Reservation, day: string): boolean {
  return (
    Date.parse(item.startsAt) < dayStart(studioDayAfter(day, 1)).getTime() &&
    Date.parse(item.endsAt) > dayStart(day).getTime()
  );
}

function timeOn(item: Reservation, day: string): string {
  const before = Date.parse(item.startsAt) <= dayStart(day).getTime();
  const after = Date.parse(item.endsAt) >= dayStart(studioDayAfter(day, 1)).getTime();
  if (before && after) {
    return 'All day';
  }
  if (before) {
    return `Until ${clock(item.endsAt)}`;
  }
  return after ? `From ${clock(item.startsAt)}` : clockRange(item.startsAt, item.endsAt);
}

interface EntryProps {
  item: Reservation;
  day: string;
  first: boolean;
  now: number;
  onPlan: (item: Reservation) => void;
  onCancel: (item: Reservation) => void;
}

function Entry({ item, day, first, now, onPlan, onCancel }: EntryProps) {
  const open = first && item.state === 'confirmed';
  const off = item.state === 'declined' || item.state === 'cancelled';
  return (
    <li className={`flex min-w-0 flex-col items-start gap-1 rounded-box p-3 ${off || item.kind === 'block' ? 'bg-hover' : 'bg-bg shadow-cell'}`}>
      <p className="flex items-center gap-1.5 text-xs text-muted">
        <span aria-hidden="true" className={`size-2 shrink-0 rounded-pill ${marks[item.kind]}`} />
        {kindLabels[item.kind]}
      </p>
      <p className={`max-w-full text-sm font-medium break-words ${off ? 'text-muted' : 'text-ink'}`}>{item.title}</p>
      <p className="text-xs text-text tabular-nums">{timeOn(item, day)}</p>
      {item.kind === 'block' ? null : (
        <p className="text-xs text-muted">
          {`${String(item.gpuMinutesNeeded)} of ${String(item.gpuMinutesOffered)} GPU minutes`}
        </p>
      )}
      <p className={`text-xs font-medium ${item.state === 'requested' ? 'text-warn' : 'text-muted'}`}>
        {stateLabels[item.state]}
      </p>
      {open && (item.kind === 'lab' || Date.parse(item.endsAt) > now) ? (
        <span className="mt-1 flex flex-wrap gap-1">
          {item.kind === 'lab' ? (
            <Button
              size="sm"
              aria-label={`Plan ${item.title}`}
              onClick={() => {
                onPlan(item);
              }}
            >
              Plan
            </Button>
          ) : null}
          {Date.parse(item.endsAt) > now ? (
            <Button
              size="sm"
              variant="ghost"
              aria-label={`Cancel ${item.title}`}
              onClick={() => {
                onCancel(item);
              }}
            >
              Cancel
            </Button>
          ) : null}
        </span>
      ) : null}
    </li>
  );
}

interface WeekViewProps {
  monday: string;
  items: readonly Reservation[];
  onPlan: (item: Reservation) => void;
  onCancel: (item: Reservation) => void;
}

export function WeekView({ monday, items, onPlan, onCancel }: WeekViewProps) {
  const [now] = useState(() => Date.now());
  const today = studioDate(new Date());
  const days = [0, 1, 2, 3, 4, 5, 6].map((offset) => studioDayAfter(monday, offset));
  const firstDay = (item: Reservation) => days.find((day) => covers(item, day));
  return (
    <div className="flex flex-col gap-3 xl:grid xl:grid-cols-7 xl:gap-2">
      {days.map((day) => {
        const entries = items.filter((item) => covers(item, day));
        return (
          <section
            key={day}
            aria-label={`${weekdayName(day)} ${shortDay(day)}`}
            className={`flex min-w-0 flex-col gap-3 rounded-lg bg-side p-3 xl:min-h-88 xl:p-2 ${entries.length === 0 ? 'max-xl:hidden' : ''}`}
          >
            <h3 className="flex items-baseline justify-between gap-1 px-1 pt-1 text-sm whitespace-nowrap">
              <span className={day === today ? 'font-medium text-action' : 'text-muted'}>
                {day === today ? 'Today' : weekdayName(day)}
              </span>
              <span className="font-medium text-ink tabular-nums">{shortDay(day)}</span>
            </h3>
            {entries.length === 0 ? null : (
              <ul className="flex flex-col gap-2">
                {entries.map((item) => (
                  <Entry
                    key={item.id}
                    item={item}
                    day={day}
                    first={firstDay(item) === day}
                    now={now}
                    onPlan={onPlan}
                    onCancel={onCancel}
                  />
                ))}
              </ul>
            )}
          </section>
        );
      })}
    </div>
  );
}
