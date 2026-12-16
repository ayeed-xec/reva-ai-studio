import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { Button } from '../../ui/Button';
import { Panel } from '../../ui/Panel';
import { Pill, type PillTone } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { formatDateTime } from '../../ui/formatDate';
import { ErrorState, LoadingState } from '../../ui/states';
import { useToasts } from '../../ui/toasts';
import { controlShape } from '../../ui/Field';
import {
  attendanceQuery,
  saveAttendance,
  type AttendanceEntry,
  type AttendanceRow,
} from './api';

type Edits = Record<string, AttendanceEntry>;

const statusWords: Record<AttendanceRow['status'], { label: string; tone: PillTone }> = {
  completed: { label: 'Completed', tone: 'ok' },
  present: { label: 'Present', tone: 'ok' },
  joined: { label: 'Joined only', tone: 'warn' },
  absent: { label: 'Absent', tone: 'err' },
};

function entryOf(row: AttendanceRow, edits: Edits): AttendanceEntry {
  return (
    edits[row.userId] ?? {
      userId: row.userId,
      present: row.present,
      completed: row.completed,
      note: row.note,
      autoSeen: row.auto,
    }
  );
}

export function AttendancePanel({ reservationId }: { reservationId: string }) {
  const client = useQueryClient();
  const show = useToasts((state) => state.show);
  const attendance = useQuery(attendanceQuery(reservationId));
  const [edits, setEdits] = useState<Edits>({});
  const [busy, setBusy] = useState(false);

  if (attendance.isPending) {
    return <LoadingState label="Loading attendance" />;
  }
  if (attendance.isError) {
    return (
      <ErrorState
        title="Attendance could not be loaded"
        detail={attendance.error.message}
        onRetry={() => void attendance.refetch()}
      />
    );
  }
  const data = attendance.data;

  function change(row: AttendanceRow, patch: Partial<AttendanceEntry>) {
    setEdits((current) => ({
      ...current,
      [row.userId]: { ...entryOf(row, current), ...patch },
    }));
  }

  async function save(confirm: boolean) {
    setBusy(true);
    try {
      const saved = await saveAttendance(reservationId, Object.values(edits), confirm);
      client.setQueryData(attendanceQuery(reservationId).queryKey, saved);
      setEdits({});
      show(confirm ? 'Attendance confirmed.' : 'Corrections saved.', 'ok');
    } catch (failure) {
      show(failure instanceof Error ? failure.message : 'Attendance was not saved.', 'err');
    } finally {
      setBusy(false);
    }
  }

  return (
    <Panel
      title="Attendance and completion"
      actions={
        <div className="flex gap-2">
          <Button disabled={busy} onClick={() => void save(false)}>
            Save corrections
          </Button>
          <Button variant="primary" disabled={busy} onClick={() => void save(true)}>
            Confirm attendance
          </Button>
        </div>
      }
    >
      <p className="px-3.5 pt-3 text-sm text-muted">
        {data.confirmedAt === null
          ? 'Marked automatically while the lab runs: present means the student joined and worked (saved, ran checks or submitted); joined only means they opened the lab but did no work. Correct anything wrong, then confirm.'
          : `Confirmed ${formatDateTime(data.confirmedAt)}.`}
        {data.finalisedAt === null ? '' : ` Automatic marks were final ${formatDateTime(data.finalisedAt)}; corrections are still kept.`}
      </p>
      <Table
        caption="Attendance"
        rows={data.rows}
        rowKey={(row) => row.userId}
        columns={[
          {
            header: 'Student',
            cell: (row) =>
              row.rollNumber === null
                ? row.name
                : `${row.name} (${row.rollNumber})`,
          },
          {
            header: 'Mark',
            cell: (row) => (
              <span className="flex flex-col items-start gap-1">
                <Pill tone={statusWords[row.status].tone}>{statusWords[row.status].label}</Pill>
                <span className="text-xs text-muted">
                  {row.correctedBy !== null
                    ? `Corrected by mentor (automatic: ${statusWords[row.autoStatus].label})`
                    : 'Automatic'}
                </span>
              </span>
            ),
          },
          {
            header: 'Present',
            cell: (row) => (
              <input
                type="checkbox"
                aria-label={`${row.name} present`}
                checked={entryOf(row, edits).present}
                onChange={(event) => {
                  change(row, { present: event.target.checked });
                }}
              />
            ),
          },
          {
            header: 'Completed',
            cell: (row) => (
              <input
                type="checkbox"
                aria-label={`${row.name} completed`}
                checked={entryOf(row, edits).completed}
                onChange={(event) => {
                  change(row, { completed: event.target.checked });
                }}
              />
            ),
          },
          {
            header: 'Activity',
            cell: (row) =>
              `CPU ${String(row.cpuMinutes)} min, GPU ${String(row.gpuMinutes)} min, ${String(row.checksRun)} checks${row.submitted ? ', submitted' : ''}`,
          },
          {
            header: 'Note',
            cell: (row) => (
              <input
                aria-label={`${row.name} note`}
                className={controlShape}
                maxLength={500}
                value={entryOf(row, edits).note ?? ''}
                onChange={(event) => {
                  change(row, { note: event.target.value });
                }}
              />
            ),
          },
        ]}
      />
    </Panel>
  );
}
