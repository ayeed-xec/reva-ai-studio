import { useQuery } from '@tanstack/react-query';
import { useEffect, useState } from 'react';
import type { components } from '../../api/schema';
import { ButtonLink } from '../../ui/Button';
import { Pill, type PillTone } from '../../ui/Pill';
import {
  STUDIO_TIME_ZONE,
  browserTimeZone,
  formatDate,
  studioDate,
  studioDayAfter,
  studioZoneLabel,
} from '../../ui/formatDate';
import { homeQueries } from './homeQueries';

export type NextTurn = components['schemas']['PlannerNextTurn'];

export type TurnPhase = 'coming' | 'soon' | 'on' | 'missed';

const phases: Record<TurnPhase, { label: string; tone: PillTone }> = {
  coming: { label: 'Coming up', tone: 'neutral' },
  soon: { label: 'Starting soon', tone: 'warn' },
  on: { label: 'On GPU now', tone: 'ok' },
  missed: { label: 'Missed', tone: 'err' },
};

export function phaseOf(turn: NextTurn, now: number): TurnPhase {
  const starts = Date.parse(turn.startsAt);
  if (turn.state === 'missed') {
    return 'missed';
  }
  if (turn.state === 'active' || now >= starts) {
    return 'on';
  }
  if (turn.state === 'notified' || starts - now <= turn.noticeMinutes * 60_000) {
    return 'soon';
  }
  return 'coming';
}

const clock = new Intl.DateTimeFormat('en-GB', {
  timeZone: STUDIO_TIME_ZONE,
  hour: '2-digit',
  minute: '2-digit',
  hourCycle: 'h23',
});

function sameZone(zone: string, at: string): boolean {
  const probe = new Date(at);
  const offset = (timeZone: string) => new Intl.DateTimeFormat('en-GB', { timeZone, hour: 'numeric', minute: 'numeric', hourCycle: 'h23' }).format(probe);
  return zone === STUDIO_TIME_ZONE || offset(zone) === offset(STUDIO_TIME_ZONE);
}

export function turnTime(turn: NextTurn, now: number, zone: string = browserTimeZone()): string {
  const label = sameZone(zone, turn.startsAt) ? '' : ` ${studioZoneLabel(turn.startsAt)}`;
  const span = `${clock.format(new Date(turn.startsAt))}–${clock.format(new Date(turn.endsAt))}${label}`;
  const on = studioDate(turn.startsAt);
  const today = studioDate(now);
  if (on === today) {
    return `Today ${span}`;
  }
  if (on === studioDayAfter(today, 1)) {
    return `Tomorrow ${span}`;
  }
  return `${formatDate(turn.startsAt)}, ${span}`;
}

export function countdown(ms: number): string {
  const total = Math.max(0, Math.floor(ms / 1000));
  const hours = Math.floor(total / 3600);
  const minutes = Math.floor((total % 3600) / 60);
  const seconds = total % 60;
  const pad = (value: number) => String(value).padStart(2, '0');
  if (hours >= 24) {
    const days = Math.floor(hours / 24);
    return `${String(days)} ${days === 1 ? 'day' : 'days'} ${String(hours % 24)} h`;
  }
  return hours > 0 ? `${String(hours)}:${pad(minutes)}:${pad(seconds)}` : `${pad(minutes)}:${pad(seconds)}`;
}

function useSecond() {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const tick = window.setInterval(() => {
      setNow(Date.now());
    }, 1000);
    return () => {
      window.clearInterval(tick);
    };
  }, []);
  return now;
}

export function seatLabel(turn: NextTurn): string {
  const group = turn.group === null ? '' : `Group ${String(turn.group)} · `;
  const first = turn.slot + 1;
  const seats =
    turn.slots >= 4
      ? 'whole share'
      : turn.slots > 1
        ? `seats ${String(first)}–${String(first + turn.slots - 1)}`
        : `seat ${String(first)}`;
  return `${group}GPU ${turn.gpuId} · share ${turn.shareId} · ${seats} (${String(turn.gpuGb)} GB)`;
}

export function NextTurnView({ turn, now }: { turn: NextTurn | null; now: number }) {
  if (turn === null) {
    return (
      <section aria-label="Your next GPU turn" className="rounded-lg border border-line bg-bg px-5 py-3 shadow-card">
        <p className="text-sm text-muted">No GPU turn booked. When your mentor books a lab, your turn shows up here.</p>
      </section>
    );
  }
  const phase = phaseOf(turn, now);
  const { label, tone } = phases[phase];
  const target = phase === 'on' ? Date.parse(turn.endsAt) : Date.parse(turn.startsAt);
  const counting = phase !== 'missed';
  return (
    <section
      aria-label="Your next GPU turn"
      className="flex flex-col gap-3 rounded-lg border border-line bg-bg p-5 shadow-card"
    >
      <div className="flex flex-wrap items-start justify-between gap-4">
        <div className="flex min-w-0 flex-col gap-1">
          <div className="flex items-center gap-2">
            <p className="text-xs font-semibold tracking-wide text-action uppercase">Your next GPU turn</p>
            <span aria-live="polite">
              <Pill tone={tone}>{label}</Pill>
            </span>
          </div>
          <p className="text-lg font-semibold text-ink">{turn.labTitle}</p>
          <p className="text-sm text-text">
            {turnTime(turn, now)} · {String(turn.minutes)} min
          </p>
          <p className="text-sm text-muted">{seatLabel(turn)}</p>
          {phase === 'missed' ? (
            <p className="text-sm text-muted">
              You did not join in time. Keep working on CPU, or ask for a spare seat from your notebook.
            </p>
          ) : null}
        </div>
        <div className="flex flex-col items-end gap-2">
          {counting ? (
            <p className="text-sm text-muted">
              {phase === 'on' ? 'Ends in ' : 'Starts in '}
              <span className="font-mono text-lg font-semibold text-ink tabular-nums">{countdown(target - now)}</span>
            </p>
          ) : null}
          {turn.labId === null ? null : (
            <ButtonLink variant="primary" to={`/notebooks/${turn.labId}`}>
              Open my lab
            </ButtonLink>
          )}
        </div>
      </div>
    </section>
  );
}

export function NextTurnCard() {
  const next = useQuery(homeQueries.nextTurn);
  const now = useSecond();
  if (next.data === undefined) {
    return null;
  }
  return <NextTurnView turn={next.data.turn ?? null} now={now} />;
}
