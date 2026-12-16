import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { useParams } from 'react-router';
import { Button, ButtonLink } from '../../ui/Button';
import { Field, Select, TextArea, TextInput } from '../../ui/Field';
import { Kpi, KpiRow } from '../../ui/Kpi';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Pill, type PillTone } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { formatDateTime } from '../../ui/formatDate';
import { ErrorState, LoadingState } from '../../ui/states';
import { useToasts } from '../../ui/toasts';
import { AttendancePanel } from './AttendancePanel';
import {
  extendTurn,
  giveSpareMinutes,
  liveClassQuery,
  liveStatusLabels,
  sendMessage,
  swapTurns,
  type LiveClass,
  type LiveStudent,
} from './api';

const statusTones: Record<LiveStudent['status'], PillTone> = {
  not_joined: 'neutral',
  on_cpu: 'info',
  on_gpu: 'ok',
  waiting: 'warn',
  stuck: 'err',
  finished: 'ok',
};

function turnText(student: LiveStudent): string {
  if (student.turn === null) {
    return 'No GPU turn';
  }
  return `${formatDateTime(student.turn.startsAt)} to ${formatDateTime(student.turn.endsAt)}`;
}

function nameOf(student: LiveStudent): string {
  return student.rollNumber === null
    ? student.name
    : `${student.name} (${student.rollNumber})`;
}

interface ActionsProps {
  live: LiveClass;
  student: LiveStudent;
}

function StudentActions({ live, student }: ActionsProps) {
  const client = useQueryClient();
  const show = useToasts((state) => state.show);
  const [body, setBody] = useState('');
  const [minutes, setMinutes] = useState('10');
  const [other, setOther] = useState('');
  const [busy, setBusy] = useState(false);
  const id = live.reservationId;

  async function act(work: () => Promise<string>) {
    setBusy(true);
    try {
      show(await work(), 'ok');
      await client.invalidateQueries({ queryKey: ['planner', 'live', id] });
    } catch (failure) {
      show(failure instanceof Error ? failure.message : 'That did not work.', 'err');
    } finally {
      setBusy(false);
    }
  }

  function onMessage(event: FormEvent) {
    event.preventDefault();
    void act(async () => {
      await sendMessage(id, student.userId, body);
      setBody('');
      return `Message sent to ${student.name}.`;
    });
  }

  const others = live.students.filter((item) => item.userId !== student.userId);
  return (
    <Panel title={`Help ${student.name}`}>
      <div className="grid gap-4 p-3.5">
        <p className="text-sm">
          {liveStatusLabels[student.status]}. GPU turn: {turnText(student)}.
        </p>
        {live.labId === null ? null : (
          <div>
            <ButtonLink to={`/notebooks/${live.labId}/students/${student.userId}`}>
              View notebook (read-only)
            </ButtonLink>
          </div>
        )}
        <form onSubmit={onMessage} className="grid gap-2">
          <Field label="Message">
            {(control) => (
              <TextArea
                {...control}
                value={body}
                maxLength={2000}
                onChange={(event) => {
                  setBody(event.target.value);
                }}
              />
            )}
          </Field>
          <div>
            <Button type="submit" variant="primary" disabled={busy || body.trim() === ''}>
              Send message
            </Button>
          </div>
        </form>
        <div className="grid gap-2">
          <Field label="Minutes" hint="Extending never moves another student's turn.">
            {(control) => (
              <TextInput
                {...control}
                type="number"
                min={1}
                max={120}
                value={minutes}
                onChange={(event) => {
                  setMinutes(event.target.value);
                }}
              />
            )}
          </Field>
          <div className="flex flex-wrap gap-2">
            <Button
              disabled={busy}
              onClick={() =>
                void act(async () => {
                  const ended = await extendTurn(id, student.userId, Number(minutes));
                  return `The turn now ends at ${formatDateTime(ended.endsAt)}.`;
                })
              }
            >
              Extend turn
            </Button>
            <Button
              disabled={busy}
              onClick={() =>
                void act(async () => {
                  const ended = await giveSpareMinutes(id, student.userId, Number(minutes));
                  return `${student.name} has a free seat until ${formatDateTime(ended.endsAt)}.`;
                })
              }
            >
              Give spare minutes
            </Button>
          </div>
        </div>
        <div className="grid gap-2">
          <Field label="Swap turns with">
            {(control) => (
              <Select
                {...control}
                value={other}
                options={[
                  { value: '', label: 'Choose a student' },
                  ...others.map((item) => ({ value: item.userId, label: nameOf(item) })),
                ]}
                onChange={(event) => {
                  setOther(event.target.value);
                }}
              />
            )}
          </Field>
          <div>
            <Button
              disabled={busy || other === ''}
              onClick={() =>
                void act(async () => {
                  await swapTurns(id, student.userId, other);
                  return 'The turns were swapped.';
                })
              }
            >
              Swap turns
            </Button>
          </div>
        </div>
      </div>
    </Panel>
  );
}

export default function LiveClassPage() {
  const { reservationId = '' } = useParams();
  const live = useQuery(liveClassQuery(reservationId));
  const [chosen, setChosen] = useState<string | null>(null);

  if (live.isPending) {
    return <LoadingState label="Loading the live class" />;
  }
  if (live.isError) {
    return (
      <ErrorState
        title="The live class could not be loaded"
        detail={live.error.message}
        onRetry={() => void live.refetch()}
      />
    );
  }
  const data = live.data;
  const student = data.students.find((item) => item.userId === chosen);
  return (
    <>
      <PageHead
        title={`Live class: ${data.title}`}
        subtitle={`${formatDateTime(data.startsAt)} to ${formatDateTime(data.endsAt)}. ${
          data.running ? 'Running now; this page refreshes by itself.' : 'Not running now.'
        }`}
      />
      <KpiRow>
        <Kpi label="Not joined" value={String(data.counts.notJoined)} />
        <Kpi label="On CPU" value={String(data.counts.onCpu)} />
        <Kpi label="On GPU" value={String(data.counts.onGpu)} />
        <Kpi label="Waiting" value={String(data.counts.waiting)} />
        <Kpi
          label="Stuck"
          value={String(data.counts.stuck)}
          detail={`No activity for ${String(data.stuckMinutes)} minutes or repeated errors`}
        />
        <Kpi label="Finished" value={String(data.counts.finished)} />
      </KpiRow>
      <Table
        caption="Students"
        rows={data.students}
        rowKey={(item) => item.userId}
        columns={[
          { header: 'Student', cell: nameOf },
          {
            header: 'Status',
            cell: (item) => (
              <Pill tone={statusTones[item.status]}>{liveStatusLabels[item.status]}</Pill>
            ),
          },
          { header: 'GPU turn', cell: turnText },
          {
            header: 'Last active',
            cell: (item) =>
              item.lastActiveAt === null
                ? '—'
                : formatDateTime(item.lastActiveAt),
          },
          { header: 'Checks', numeric: true, cell: (item) => String(item.checksRun) },
          {
            header: 'Action',
            cell: (item) => (
              <Button
                aria-label={`Help ${item.name}`}
                onClick={() => {
                  setChosen(item.userId);
                }}
              >
                Help
              </Button>
            ),
          },
        ]}
      />
      {student === undefined ? null : <StudentActions live={data} student={student} />}
      <AttendancePanel reservationId={data.reservationId} />
    </>
  );
}
