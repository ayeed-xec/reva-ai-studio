import type { PillTone } from '../../ui/Pill';
import type { NotebookVersion } from './api';
import { STUDIO_TIME_ZONE } from '../../ui/formatDate';

export const kindLabels: Record<NotebookVersion['kind'], { label: string; tone: PillTone }> = {
  manual: { label: 'Saved by you', tone: 'info' },
  submitted: { label: 'Automatic: submitted for grading', tone: 'neutral' },
  session_ended: { label: 'Automatic: notebook stopped', tone: 'neutral' },
  before_restore: { label: 'Automatic: before a restore', tone: 'neutral' },
};

export const AUTO_NOTE = 'Saved automatically';

export function savedWhileWorking(version: NotebookVersion) {
  return version.kind === 'manual' && version.automatic;
}

export function kindText(version: NotebookVersion) {
  return savedWhileWorking(version) ? 'Automatic: while you worked' : kindLabels[version.kind].label;
}

const moment = new Intl.DateTimeFormat('en-IN', {
  timeZone: STUDIO_TIME_ZONE,
  day: 'numeric',
  month: 'short',
  hour: '2-digit',
  minute: '2-digit',
  hourCycle: 'h23',
});

export function savedAt(version: NotebookVersion) {
  return moment.format(new Date(version.saved_at));
}

export function sizeText(bytes: number) {
  if (bytes >= 1024 * 1024) {
    return `${(bytes / (1024 * 1024)).toFixed(1)} MB`;
  }
  return `${String(Math.max(1, Math.round(bytes / 1024)))} KB`;
}

export function noteText(version: NotebookVersion) {
  return version.note === '' ? 'No note' : version.note;
}

export const keepRule = (keeps: number) =>
  `We keep your ${String(keeps)} most recent versions. When there are more, the oldest automatic ones go first.`;

export const tooLarge =
  'This notebook is bigger than 20 MB, so it cannot be saved as a version. Clear the large outputs (Edit, then Clear Outputs of All Cells), save, and try again.';
