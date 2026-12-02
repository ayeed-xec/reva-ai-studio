import type { ClassSlot, Rung, Runtime } from './api';

export const rungLabels: Record<Rung, string> = {
  cpu_only: 'CPU only: classical ML',
  class_model: 'Use the class LLM (shared)',
  frozen_model: 'Use a frozen model: vision, speech, sentiment (shared)',
  training_slice: 'Train a small network as a class (shared GPU slice)',
};

export const runtimeLabels: Record<Runtime, string> = {
  browser: 'In the browser',
  server: 'On a notebook server',
};

export const readyReasons: Record<Exclude<Rung, 'training_slice'>, string> = {
  cpu_only: 'CPU notebooks only. Nothing to reserve.',
  class_model: 'The class LLM is always on. Each student gets one request at a time, with a visible queue position.',
  frozen_model: 'This model is already on the small-model server. No reservation needed.',
};

const day = new Intl.DateTimeFormat('en-IN', { weekday: 'short', day: 'numeric', month: 'short' });
const clock = new Intl.DateTimeFormat('en-IN', { hour: '2-digit', minute: '2-digit', hour12: false });

export function formatMoment(iso: string) {
  const moment = new Date(iso);
  return `${day.format(moment)}, ${clock.format(moment)}`;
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
