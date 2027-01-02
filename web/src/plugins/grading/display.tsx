import { Pill, type PillTone } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import type { GradingCheck, GradingFeedback, GradingScore, SubmissionState } from './api';
import { formatDateTime } from '../../ui/formatDate';

const states: Record<SubmissionState, { label: string; tone: PillTone; next: string | null }> = {
  queued: { label: 'Waiting to be graded', tone: 'info', next: null },
  graded: { label: 'Graded', tone: 'ok', next: null },
  timed_out: {
    label: 'Took too long to run',
    tone: 'warn',
    next: 'Check for loops that never end, then submit again.',
  },
  stopped: {
    label: 'The grader stopped this run',
    tone: 'err',
    next: 'Submit again; if it repeats, tell your faculty.',
  },
};

export function StatePill({ state }: { state: SubmissionState }) {
  return <Pill tone={states[state].tone}>{states[state].label}</Pill>;
}

const shortStates: Record<SubmissionState, string> = {
  queued: 'Waiting',
  graded: 'Graded',
  timed_out: 'Too slow',
  stopped: 'Stopped',
};

export function shortState(state: SubmissionState) {
  return shortStates[state];
}

export function nextStep(state: SubmissionState) {
  return states[state].next;
}

export function LateBadge({ late }: { late: boolean }) {
  return late ? <Pill tone="warn">Late</Pill> : null;
}

export function scoreText(score: GradingScore | null) {
  return score === null ? '—' : `${String(score.points)} / ${String(score.points_possible)}`;
}

export function pointsText(points: number | null, possible: number | null) {
  return points === null || possible === null ? '—' : `${String(points)} / ${String(possible)}`;
}

export function when(timestamp: string) {
  return formatDateTime(timestamp);
}

export function limitText(seconds: number) {
  return seconds < 120 ? `${String(seconds)} seconds` : `${String(Math.round(seconds / 60))} minutes`;
}

export function submittedText(submitted: number, enrolled: number) {
  return `${String(submitted)} of ${String(enrolled)}`;
}

export function Feedback({ feedback }: { feedback: GradingFeedback }) {
  const lines = [feedback.crash?.text, feedback.first_failing_check?.text].filter(
    (line): line is string => line !== undefined,
  );
  if (lines.length === 0) {
    return null;
  }
  return (
    <div role="note" aria-label="What to fix first" className="flex flex-col gap-1 rounded-box bg-side p-4">
      <p className="text-xs font-semibold text-muted">What to fix first</p>
      {lines.map((line) => (
        <p key={line} className="text-sm text-ink">
          {line}
        </p>
      ))}
    </div>
  );
}

export function ChecksTable({ checks }: { checks: readonly GradingCheck[] }) {
  return (
    <Table
      caption="Check results"
      rows={checks}
      rowKey={(check) => check.name}
      columns={[
        {
          header: 'Check',
          cell: (check) => (
            <span className="flex flex-col gap-0.5">
              <span className="font-mono break-words">{check.name}</span>
              {check.passed || check.message === '' ? null : (
                <span className="break-words text-muted">{check.message}</span>
              )}
            </span>
          ),
        },
        {
          header: 'Result',
          cell: (check) => <Pill tone={check.passed ? 'ok' : 'err'}>{check.passed ? 'Passed' : 'Failed'}</Pill>,
        },
        { header: 'Points', numeric: true, cell: (check) => <span className="whitespace-nowrap">{`${String(check.passed ? check.points : 0)} / ${String(check.points)}`}</span> },
      ]}
    />
  );
}
