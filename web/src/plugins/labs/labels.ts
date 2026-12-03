import type { PillTone } from '../../ui/Pill';
import type { ClassSlot, LabStatus, LabTeamRole, Rung, Runtime } from './api';

export const rungLabels: Record<Rung, string> = {
  cpu_only: 'No GPU: classical machine learning',
  class_model: 'Ask the class model (shared, no GPU booking)',
  frozen_model: 'Use a ready-made model: vision, speech, sentiment',
  training_slice: 'Train a small model together (needs the class GPU for the session)',
};

export const runtimeLabels: Record<Runtime, string> = {
  browser: 'In the browser (nothing to install)',
  server: 'On a REVA server (faster, supports PyTorch)',
};

export const statusLabels: Record<LabStatus, { label: string; tone: PillTone }> = {
  not_started: { label: 'Not started', tone: 'neutral' },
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

const day = new Intl.DateTimeFormat('en-IN', { weekday: 'short', day: 'numeric', month: 'short' });
const clock = new Intl.DateTimeFormat('en-IN', { hour: '2-digit', minute: '2-digit', hour12: false });
const date = new Intl.DateTimeFormat('en-IN', { day: 'numeric', month: 'short' });

export function formatMoment(iso: string) {
  const moment = new Date(iso);
  return `${day.format(moment)}, ${clock.format(moment)}`;
}

export function formatDate(iso: string) {
  return date.format(new Date(iso));
}

export function formatPeriod(startsAt: string, endsAt: string) {
  return `${formatMoment(startsAt)} to ${clock.format(new Date(endsAt))}`;
}

export function describeSlot(slot: ClassSlot) {
  return `${slot.name}, ${formatPeriod(slot.starts_at, slot.ends_at)}`;
}

export function toLocalInput(moment: Date) {
  const offset = moment.getTimezoneOffset() * 60 * 1000;
  return new Date(moment.getTime() - offset).toISOString().slice(0, 16);
}

export function fromLocalInput(value: string) {
  return new Date(value).toISOString();
}

export function endOfDay(value: string) {
  return value === '' ? null : fromLocalInput(`${value}T23:59`);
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
