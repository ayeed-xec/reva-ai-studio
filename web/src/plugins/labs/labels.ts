import type { PillTone } from '../../ui/Pill';
import type { ClassSlot, LabStatus, LabTeamRole, LiveStudent, Rung, Runtime } from './api';
import { STUDIO_TIME_ZONE, formatClock, fromStudioInput } from '../../ui/formatDate';

export const rungLabels: Record<Rung, string> = {
  cpu_only: 'No GPU: classical machine learning',
  class_model: 'Ask the class model (shared, no GPU booking)',
  frozen_model: 'Use a ready-made model: vision, speech, sentiment',
  training_slice: 'Train a small model together (needs the class GPU for the session)',
};

export const runtimeLabels: Record<Runtime, string> = {
  browser: 'In the browser (nothing to install)',
  server: 'On a REVA server (faster, supports PyTorch)',
  either: 'Students choose: their browser or a class GPU share',
};

export const statusLabels: Record<LabStatus, { label: string; tone: PillTone }> = {
  not_started: { label: 'Not submitted', tone: 'neutral' },
  submitted: { label: 'Submitted', tone: 'info' },
  graded: { label: 'Graded', tone: 'ok' },
};

export const roleLabels: Record<LabTeamRole, string> = {
  lead: 'Lead',
  teacher: 'Teacher',
};

export const readyReasons: Record<Exclude<Rung, 'training_slice'>, string> = {
  cpu_only: 'No GPU is needed. Nothing to reserve.',
  class_model: 'The class model is always on. Each student gets one request at a time and sees their place in line.',
  frozen_model: 'This model is already running. No reservation needed.',
};

const day = new Intl.DateTimeFormat('en-IN', { timeZone: STUDIO_TIME_ZONE, weekday: 'short', day: 'numeric', month: 'short' });
const date = new Intl.DateTimeFormat('en-IN', { timeZone: STUDIO_TIME_ZONE, day: 'numeric', month: 'short' });

export function formatMoment(iso: string) {
  const moment = new Date(iso);
  return `${day.format(moment)}, ${formatClock(moment)}`;
}

const DAY_MS = 24 * 60 * 60 * 1000;

export function dueIn(iso: string, now: Date) {
  const left = new Date(iso).getTime() - now.getTime();
  if (left < 0) {
    return { label: 'Past due', soon: true };
  }
  const days = Math.floor(left / DAY_MS);
  const label = days === 0 ? 'Due within a day' : `Due in ${String(days)} ${days === 1 ? 'day' : 'days'}`;
  return { label, soon: days < 2 };
}

export function formatDate(iso: string) {
  return date.format(new Date(iso));
}

export function formatPeriod(startsAt: string, endsAt: string) {
  return `${formatMoment(startsAt)} to ${formatClock(endsAt)}`;
}

export function describeSlot(slot: ClassSlot) {
  return `${slot.name}, ${formatPeriod(slot.starts_at, slot.ends_at)}`;
}

export function endOfDay(value: string) {
  return value === '' ? null : fromStudioInput(`${value}T23:59`);
}

export function nextFullHour(now: Date) {
  const next = new Date(now);
  next.setHours(next.getHours() + 1, 0, 0, 0);
  return next;
}

export function batchName(names: ReadonlyMap<string, string>, id: string) {
  return names.get(id) ?? 'A batch you do not teach';
}

export function teamSummary(team: readonly { display_name: string; role: LabTeamRole }[]) {
  const lead = team.filter((member) => member.role === 'lead').map((member) => member.display_name);
  return lead.length === 0 ? null : lead.join(', ');
}

export const progressLabels: Record<LiveStudent['progress'], string> = {
  done: 'Done',
  working: 'Working',
  stuck: 'Stuck',
  not_signed_in: 'Not signed in yet',
};

export const answerLengthTokens = [64, 128, 256, 512, 1024, 2048];

export function answerWords(tokens: number) {
  return Math.round((tokens * 0.75) / 10) * 10;
}

export function answerLengthLabel(tokens: number, usual: number) {
  const words = `About ${String(answerWords(tokens))} words`;
  return tokens === usual ? `${words} (usual)` : words;
}

export function isRunning(slot: Pick<ClassSlot, 'starts_at' | 'ends_at'>, now: Date) {
  return new Date(slot.starts_at) <= now && now < new Date(slot.ends_at);
}
