import { Pill, type PillTone } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import type { GradingCheck, GradingScore, SubmissionState } from './api';

const states: Record<SubmissionState, { label: string; tone: PillTone }> = {
  queued: { label: 'Waiting to be graded', tone: 'info' },
  graded: { label: 'Graded', tone: 'ok' },
  timed_out: { label: 'Exceeded time limit', tone: 'warn' },
  stopped: { label: 'Stopped', tone: 'err' },
};

export function StatePill({ state }: { state: SubmissionState }) {
  return <Pill tone={states[state].tone}>{states[state].label}</Pill>;
}

export function scoreText(score: GradingScore | null) {
  return score === null ? '—' : `${String(score.points)} / ${String(score.points_possible)}`;
}

export function pointsText(points: number | null, possible: number | null) {
  return points === null || possible === null ? '—' : `${String(points)} / ${String(possible)}`;
}

export function when(timestamp: string) {
  return new Date(timestamp).toLocaleString();
}

export function limitText(seconds: number) {
  return seconds < 120 ? `${String(seconds)} seconds` : `${String(Math.round(seconds / 60))} minutes`;
}

export function ChecksTable({ checks }: { checks: readonly GradingCheck[] }) {
  return (
    <Table
      caption="Check results"
      rows={checks}
      rowKey={(check) => check.name}
      columns={[
        { header: 'Check', cell: (check) => <span className="font-mono">{check.name}</span> },
        {
          header: 'Result',
          cell: (check) => <Pill tone={check.passed ? 'ok' : 'err'}>{check.passed ? 'Passed' : 'Failed'}</Pill>,
        },
        { header: 'Points', numeric: true, cell: (check) => `${String(check.passed ? check.points : 0)} / ${String(check.points)}` },
        { header: 'Why it failed', cell: (check) => (check.message === '' ? '—' : check.message) },
      ]}
    />
  );
}
