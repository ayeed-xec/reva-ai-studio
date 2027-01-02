import { Pill, type PillTone } from '../../ui/Pill';
import type { JobState, WindowState } from './api';
import { STUDIO_TIME_ZONE } from '../../ui/formatDate';

const jobLabels: Record<JobState, string> = {
  waiting: 'Waiting',
  running: 'Running',
  succeeded: 'Finished',
  failed: 'Failed',
  stopped: 'Stopped',
};

const jobTones: Record<JobState, PillTone> = {
  waiting: 'info',
  running: 'ok',
  succeeded: 'ok',
  failed: 'err',
  stopped: 'warn',
};

const windowLabels: Record<WindowState, string> = {
  requested: 'Waiting for approval',
  approved: 'Approved',
  declined: 'Declined',
};

const windowTones: Record<WindowState, PillTone> = {
  requested: 'info',
  approved: 'ok',
  declined: 'err',
};

export function JobStatePill({ state }: { state: JobState }) {
  return <Pill tone={jobTones[state]}>{jobLabels[state]}</Pill>;
}

export function WindowStatePill({ state }: { state: WindowState }) {
  return <Pill tone={windowTones[state]}>{windowLabels[state]}</Pill>;
}

const moment = new Intl.DateTimeFormat('en-GB', {
  timeZone: STUDIO_TIME_ZONE,
  weekday: 'short',
  day: 'numeric',
  month: 'short',
  hour: '2-digit',
  minute: '2-digit',
});

export function span(startsAt: string, endsAt: string) {
  return `${moment.format(new Date(startsAt))} to ${moment.format(new Date(endsAt))}`;
}
