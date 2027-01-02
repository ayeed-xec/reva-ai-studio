import type { BatchLab } from './labsOfBatches';
import { STUDIO_TIME_ZONE } from '../../ui/formatDate';

export const shortDay = new Intl.DateTimeFormat('en-IN', { timeZone: STUDIO_TIME_ZONE, weekday: 'short', day: 'numeric', month: 'short' });

export function byNextDue(labs: readonly BatchLab[], now: number): BatchLab[] {
  const due = (lab: BatchLab) => Date.parse(lab.dueAt);
  const coming = labs.filter((lab) => due(lab) >= now).sort((one, other) => due(one) - due(other));
  const past = labs.filter((lab) => due(lab) < now).sort((one, other) => due(other) - due(one));
  return [...coming, ...past];
}

export function nextDue(labs: readonly BatchLab[], now: number): string {
  const first = byNextDue(labs, now)[0];
  return first === undefined || Date.parse(first.dueAt) < now ? 'None' : shortDay.format(new Date(first.dueAt));
}

const momentFormat = new Intl.DateTimeFormat('en-IN', { timeZone: STUDIO_TIME_ZONE, weekday: 'short', day: 'numeric', month: 'short', hour: '2-digit', minute: '2-digit', hourCycle: 'h23' });

export function moment(at: string): string {
  return momentFormat.format(new Date(at));
}
