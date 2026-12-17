import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { Button } from '../../ui/Button';
import { Panel } from '../../ui/Panel';
import { Pill, type PillTone } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { formatDateTime } from '../../ui/formatDate';
import { ErrorState, LoadingState } from '../../ui/states';
import { useToasts } from '../../ui/toasts';
import { Field, TextInput, controlShape } from '../../ui/Field';
import {
  attendanceQuery,
  markAttendanceRows,
  saveAttendance,
  type AttendanceEntry,
  type AttendanceRow,
  type AttendanceRowAction,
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

const actionWords: Record<AttendanceRowAction, string> = {
  confirm: 'confirmed',
  present: 'marked present',
  absent: 'marked absent',
  automatic: 'back to automatic',
};

function source(row: AttendanceRow): string {
  if (row.confirmedAt !== null) {
    return `Mentor confirmed: ${row.confirmedByName ?? 'mentor'}, ${formatDateTime(row.confirmedAt)}`;
  }
  if (row.correctedBy !== null) {
    return `Corrected by ${row.correctedByName ?? 'mentor'} (automatic: ${statusWords[row.autoStatus].label})`;
  }
  return 'Automatic';
}

function matches(row: AttendanceRow, filter: string): boolean {
  const wanted = filter.trim().toLowerCase();
  return (
    wanted === '' ||
    row.name.toLowerCase().includes(wanted) ||
    (row.rollNumber ?? '').toLowerCase().includes(wanted)
  );
}

function students(count: number): string {
  return count === 1 ? '1 student' : `${String(count)} students`;
}

export function AttendancePanel({ reservationId }: { reservationId: string }) {
  const client = useQueryClient();
  const show = useToasts((state) => state.show);
  const attendance = useQuery(attendanceQuery(reservationId));
  const [edits, setEdits] = useState<Edits>({});
  const [busy, setBusy] = useState(false);
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set());
  const [filter, setFilter] = useState('');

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
  const shown = data.rows.filter((row) => matches(row, filter));
  const chosen = data.rows.filter((row) => selected.has(row.userId));

  function toggle(userId: string, on: boolean) {
    setSelected((current) => {
      const next = new Set(current);
      if (on) {
        next.add(userId);
      } else {
        next.delete(userId);
      }
      return next;
    });
  }

  async function act(action: AttendanceRowAction, rows: AttendanceRow[]) {
    if (rows.length === 0) {
      return;
    }
    setBusy(true);
    try {
      const outcome = await markAttendanceRows(
        reservationId,
        action,
        rows.map((row) => ({
          userId: row.userId,
          present: row.present,
          completed: row.completed,
          correctedBy: row.correctedBy,
          confirmedBy: row.confirmedBy,
        })),
      );
      client.setQueryData(attendanceQuery(reservationId).queryKey, outcome.attendance);
      setEdits((current) =>
        Object.fromEntries(
          Object.entries(current).filter(([userId]) => !outcome.changed.includes(userId)),
        ),
      );
      setSelected(
        (current) => new Set([...current].filter((userId) => outcome.kept.includes(userId))),
      );
      if (outcome.kept.length > 0) {
        show(
          `${students(outcome.changed.length)} ${actionWords[action]}. ${students(outcome.kept.length)} kept: someone else corrected them meanwhile, so check and try again.`,
          'err',
        );
      } else {
        show(`${students(outcome.changed.length)} ${actionWords[action]}.`, 'ok');
      }
    } catch (failure) {
      show(failure instanceof Error ? failure.message : 'Attendance was not saved.', 'err');
    } finally {
      setBusy(false);
    }
  }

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
        {data.finalisedAt === null
          ? ''
          : ` Automatic marks were final ${formatDateTime(data.finalisedAt)}; corrections are still kept.`}
      </p>
      <div className="flex flex-wrap items-end gap-2 px-3.5 pt-3">
        <div className="w-56">
          <Field label="Find a student">
            {(control) => (
              <TextInput
                {...control}
                value={filter}
                onChange={(event) => {
                  setFilter(event.target.value);
                }}
              />
            )}
          </Field>
        </div>
        <label className="flex items-center gap-1.5 text-sm">
          <input
            type="checkbox"
            checked={data.rows.length > 0 && chosen.length === data.rows.length}
            ref={(box) => {
              if (box !== null) {
                box.indeterminate = chosen.length > 0 && chosen.length < data.rows.length;
              }
            }}
            onChange={(event) => {
              setSelected(
                event.target.checked ? new Set(data.rows.map((row) => row.userId)) : new Set(),
              );
            }}
          />
          Select all
        </label>
        <Button
          size="sm"
          disabled={shown.length === 0}
          onClick={() => {
            setSelected(new Set(shown.map((row) => row.userId)));
          }}
        >
          Select filtered ({shown.length})
        </Button>
        <span className="text-sm text-muted" aria-live="polite">
          {chosen.length === 0 ? 'No students selected' : `${students(chosen.length)} selected`}
        </span>
      </div>
      <div className="flex flex-wrap gap-2 px-3.5 py-3" role="group" aria-label="Selected students">
        <Button
          size="sm"
          variant="primary"
          disabled={busy || chosen.length === 0}
          onClick={() => void act('confirm', chosen)}
        >
          Confirm selected
        </Button>
        <Button
          size="sm"
          disabled={busy || chosen.length === 0}
          onClick={() => void act('present', chosen)}
        >
          Mark selected present
        </Button>
        <Button
          size="sm"
          disabled={busy || chosen.length === 0}
          onClick={() => void act('absent', chosen)}
        >
          Mark selected absent
        </Button>
      </div>
      <Table
        caption="Attendance"
        rows={shown}
        rowKey={(row) => row.userId}
        columns={[
          {
            header: 'Select',
            cell: (row) => (
              <input
                type="checkbox"
                aria-label={`Select ${row.name}`}
                checked={selected.has(row.userId)}
                onChange={(event) => {
                  toggle(row.userId, event.target.checked);
                }}
              />
            ),
          },
          {
            header: 'Student',
            cell: (row) => (row.rollNumber === null ? row.name : `${row.name} (${row.rollNumber})`),
          },
          {
            header: 'Mark',
            cell: (row) => (
              <span className="flex flex-col items-start gap-1">
                <Pill tone={statusWords[row.status].tone}>{statusWords[row.status].label}</Pill>
                <span className="text-xs text-muted">{source(row)}</span>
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
          {
            header: 'Actions',
            cell: (row) => (
              <span className="flex flex-wrap gap-1">
                <Button
                  size="sm"
                  aria-label={`Confirm ${row.name}`}
                  disabled={busy || row.confirmedAt !== null}
                  onClick={() => void act('confirm', [row])}
                >
                  Confirm
                </Button>
                {data.finalisedAt === null &&
                (row.correctedBy !== null || row.confirmedAt !== null) ? (
                  <Button
                    size="sm"
                    variant="ghost"
                    aria-label={`Return ${row.name} to automatic`}
                    disabled={busy}
                    onClick={() => void act('automatic', [row])}
                  >
                    Back to automatic
                  </Button>
                ) : null}
              </span>
            ),
          },
        ]}
      />
    </Panel>
  );
}
