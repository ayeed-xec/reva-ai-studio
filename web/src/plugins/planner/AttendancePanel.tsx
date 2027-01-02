import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { Button } from '../../ui/Button';
import { ConfirmButton } from '../../ui/Dialog';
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
import { useUnsaved } from '../../shell/unsaved';

const SHOWN = 20;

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

function activity(row: AttendanceRow): string {
  return `CPU ${String(row.cpuMinutes)} min, GPU ${String(row.gpuMinutes)} min, ${String(row.checksRun)} checks${row.submitted ? ', submitted' : ''}`;
}

function students(count: number): string {
  return count === 1 ? '1 student' : `${String(count)} students`;
}

export function AttendancePanel({ reservationId }: { reservationId: string }) {
  const client = useQueryClient();
  const show = useToasts((state) => state.show);
  const attendance = useQuery(attendanceQuery(reservationId));
  const [edits, setEdits] = useState<Edits>({});
  useUnsaved(Object.keys(edits).length > 0);
  const [busy, setBusy] = useState(false);
  const [selected, setSelected] = useState<ReadonlySet<string>>(new Set());
  const [filter, setFilter] = useState('');
  const [all, setAll] = useState(false);

  if (attendance.isPending) {
    return <LoadingState label="Loading attendance" />;
  }
  if (attendance.data === undefined) {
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
  const listed = all ? shown : shown.slice(0, SHOWN);
  const unsaved = Object.keys(edits).length;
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
      const typed = rows.flatMap((row) => edits[row.userId] ?? []);
      let current = rows;
      if (typed.length > 0) {
        const saved = await saveAttendance(reservationId, typed, false);
        client.setQueryData(attendanceQuery(reservationId).queryKey, saved);
        const ids = new Set(rows.map((row) => row.userId));
        current = saved.rows.filter((row) => ids.has(row.userId));
      }
      const outcome = await markAttendanceRows(
        reservationId,
        action,
        current.map((row) => ({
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
      id="attendance"
      flush
      title="Attendance and completion"
      actions={
        <div className="flex flex-wrap gap-2">
          <Button disabled={busy || unsaved === 0} onClick={() => void save(false)}>
            {unsaved === 0 ? 'Save corrections' : `Save corrections (${String(unsaved)})`}
          </Button>
          <ConfirmButton
            variant="primary"
            disabled={busy || data.rows.length === 0}
            title={`Confirm attendance for ${students(data.rows.length)}?`}
            detail={`${unsaved === 0 ? '' : 'Your corrections are saved too. '}Automatic marking stops for this class. You can still correct a student afterwards.`}
            confirm="Confirm for the class"
            onConfirm={() => void save(true)}
          >
            Confirm attendance
          </ConfirmButton>
        </div>
      }
    >
      <div className="flex max-w-[80ch] flex-col gap-1 px-6 text-sm text-muted">
        {data.confirmedAt === null ? (
          <p>
            Marked automatically while the lab runs. Present means the student worked: saved, ran checks or submitted.
            Joined only means they opened the lab but did no work. Correct anything wrong, then confirm.
          </p>
        ) : (
          <p>{`Confirmed ${formatDateTime(data.confirmedAt)}.`}</p>
        )}
        {data.finalisedAt === null ? null : (
          <p>{`Automatic marks were final ${formatDateTime(data.finalisedAt)}. Corrections are still kept.`}</p>
        )}
      </div>
      <div className="flex flex-wrap items-end gap-x-4 gap-y-3 px-6 pt-5">
        <div className="w-full sm:w-64">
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
        <label className="flex h-11 cursor-pointer items-center gap-2 text-sm">
          <input
            type="checkbox"
            className="size-4 accent-action"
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
        <div className="flex h-11 items-center">
          <Button
            size="sm"
            disabled={shown.length === 0}
            onClick={() => {
              setSelected(new Set(shown.map((row) => row.userId)));
            }}
          >
            Select filtered ({shown.length})
          </Button>
        </div>
      </div>
      <div className="flex flex-wrap items-center gap-2 px-6 py-4" role="group" aria-label="Selected students">
        <span className="mr-2 text-sm text-muted" aria-live="polite">
          {chosen.length === 0 ? 'No students selected' : `${students(chosen.length)} selected`}
        </span>
        <Button
          size="sm"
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
        rows={listed}
        rowKey={(row) => row.userId}
        columns={[
          {
            header: 'Student',
            cell: (row) => (
              <label className="flex cursor-pointer items-start gap-3 max-sm:text-left">
                <input
                  type="checkbox"
                  className="mt-0.5 size-4 shrink-0 accent-action"
                  aria-label={`Select ${row.name}`}
                  checked={selected.has(row.userId)}
                  onChange={(event) => {
                    toggle(row.userId, event.target.checked);
                  }}
                />
                <span className="flex flex-col gap-0.5">
                  <span className="font-medium text-ink">{row.name}</span>
                  {row.rollNumber === null ? null : <span className="text-xs text-muted">{row.rollNumber}</span>}
                  <span className="text-xs text-muted">{activity(row)}</span>
                </span>
              </label>
            ),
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
                className="size-4 accent-action"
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
                className="size-4 accent-action"
                aria-label={`${row.name} completed`}
                checked={entryOf(row, edits).completed}
                onChange={(event) => {
                  change(row, { completed: event.target.checked });
                }}
              />
            ),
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
      {shown.length <= SHOWN ? null : (
        <div className="px-6 pt-4">
          <Button
            aria-expanded={all}
            onClick={() => {
              setAll(!all);
            }}
          >
            {all ? 'Show fewer' : `Show all ${String(shown.length)}`}
          </Button>
        </div>
      )}
    </Panel>
  );
}
