import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { useParams } from 'react-router';
import { Button, ButtonLink, buttonClass } from '../../ui/Button';
import { Dialog, DialogActions } from '../../ui/Dialog';
import { Field, Select, TextArea, TextInput } from '../../ui/Field';
import { PageHead } from '../../ui/PageHead';
import { Pill, type PillTone } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { formatDateTime, studioDate } from '../../ui/formatDate';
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
import { clock, clockRange, span } from './moments';

const statusTones: Record<LiveStudent['status'], PillTone> = {
  not_joined: 'neutral',
  on_cpu: 'info',
  on_gpu: 'ok',
  waiting: 'warn',
  stuck: 'err',
  finished: 'ok',
};

function turnText(live: LiveClass, student: LiveStudent): string {
  const { turn } = student;
  if (turn === null) {
    return 'No GPU turn';
  }
  return studioDate(turn.startsAt) === studioDate(live.startsAt)
    ? clockRange(turn.startsAt, turn.endsAt)
    : span(turn.startsAt, turn.endsAt);
}

function activeText(live: LiveClass, student: LiveStudent): string {
  const { lastActiveAt } = student;
  if (lastActiveAt === null) {
    return 'Not yet';
  }
  return studioDate(lastActiveAt) === studioDate(live.startsAt) ? clock(lastActiveAt) : formatDateTime(lastActiveAt);
}

type Show = LiveStudent['status'] | null;

const byNeed: readonly LiveStudent['status'][] = ['stuck', 'waiting', 'not_joined', 'on_cpu', 'on_gpu', 'finished'];

function Counts({ live, show, onShow }: { live: LiveClass; show: Show; onShow: (show: Show) => void }) {
  const { counts } = live;
  const figures: Record<LiveStudent['status'], number> = {
    stuck: counts.stuck,
    waiting: counts.waiting,
    not_joined: counts.notJoined,
    on_cpu: counts.onCpu,
    on_gpu: counts.onGpu,
    finished: counts.finished,
  };
  return (
    <section aria-label="Class now" className="flex flex-col gap-3">
      <div className="grid grid-cols-3 gap-3 lg:grid-cols-6">
        {byNeed.map((status) => (
          <button
            key={status}
            type="button"
            aria-pressed={show === status}
            onClick={() => {
              onShow(show === status ? null : status);
            }}
            className="flex flex-col gap-1 rounded-lg bg-bg px-4 py-4 text-left shadow-cell hover:bg-side aria-pressed:shadow-cell-active sm:px-5"
          >
            <span className="text-sm text-muted">{liveStatusLabels[status]}</span>{' '}
            <span
              className={`text-xl font-medium tracking-tight tabular-nums ${status === 'stuck' && figures[status] > 0 ? 'text-err' : 'text-ink'}`}
            >
              {figures[status]}
            </span>
          </button>
        ))}
      </div>
      <p className="text-sm text-muted">
        {`Stuck means no activity for ${String(live.stuckMinutes)} minutes or repeated errors.`}
      </p>
    </section>
  );
}

function nameOf(student: LiveStudent): string {
  return student.rollNumber === null
    ? student.name
    : `${student.name} (${student.rollNumber})`;
}

interface ActionsProps {
  live: LiveClass;
  student: LiveStudent;
  onClose: () => void;
}

function StudentActions({ live, student, onClose }: ActionsProps) {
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
    <Dialog
      title={`Help ${student.name}`}
      description={`${liveStatusLabels[student.status]}. ${student.turn === null ? 'No GPU turn' : `GPU turn ${turnText(live, student)}`}.`}
      onClose={onClose}
      wide
    >
      <div className="flex flex-col gap-7">
        {live.labId === null ? null : (
          <div>
            <ButtonLink to={`/notebooks/${live.labId}/students/${student.userId}`}>
              View notebook (read-only)
            </ButtonLink>
          </div>
        )}
        <form onSubmit={onMessage} className="flex flex-col gap-3">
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
        <div className="grid gap-7 sm:grid-cols-2">
          <div className="flex flex-col gap-3">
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
          <div className="flex flex-col gap-3">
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
        <DialogActions>
          <Button onClick={onClose}>Close</Button>
        </DialogActions>
      </div>
    </Dialog>
  );
}

const SHOWN = 20;
const SEARCH_FROM = 9;

function Students({ live, show, onHelp }: { live: LiveClass; show: Show; onHelp: (id: string) => void }) {
  const [search, setSearch] = useState('');
  const [all, setAll] = useState(false);
  const wanted = search.trim().toLowerCase();
  const found = live.students
    .filter((item) => (show === null || item.status === show) && nameOf(item).toLowerCase().includes(wanted))
    .sort((one, other) => byNeed.indexOf(one.status) - byNeed.indexOf(other.status));
  const rows = all ? found : found.slice(0, SHOWN);
  return (
    <section aria-label="Students" className="relative flex flex-col gap-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h2 aria-live="polite" className="text-lg font-medium tracking-tight text-ink">
          {`${show === null ? 'Students' : liveStatusLabels[show]} (${String(found.length)})`}
        </h2>
        {live.students.length < SEARCH_FROM ? null : (
          <div className="w-full sm:w-72">
            <TextInput
              type="search"
              aria-label="Find in this class"
              placeholder="Name or roll number"
              value={search}
              onChange={(event) => {
                setSearch(event.target.value);
              }}
            />
          </div>
        )}
      </div>
      {found.length === 0 ? (
        <p className="text-sm text-muted">
          {live.students.length === 0 ? 'This batch has no students yet.' : 'No student matches.'}
        </p>
      ) : (
        <Table
          caption="Students"
          rows={rows}
          rowKey={(item) => item.userId}
          columns={[
            {
              header: 'Student',
              cell: (item) => (
                <span className="flex flex-col">
                  <span className="font-medium text-ink">{item.name}</span>
                  {item.rollNumber === null ? null : <span className="text-xs text-muted">{item.rollNumber}</span>}
                </span>
              ),
            },
            {
              header: 'Now',
              cell: (item) => (
                <span className="flex flex-col items-start gap-1">
                  <Pill tone={statusTones[item.status]}>{liveStatusLabels[item.status]}</Pill>
                  <span className="text-xs text-muted tabular-nums">
                    {item.turn === null ? 'No GPU turn' : `GPU ${turnText(live, item)}`}
                  </span>
                </span>
              ),
            },
            {
              header: 'Last active',
              cell: (item) => (
                <span className="flex flex-col">
                  <span className="tabular-nums">{activeText(live, item)}</span>
                  <span className="text-xs text-muted">
                    {item.checksRun === 1 ? '1 check' : `${String(item.checksRun)} checks`}
                  </span>
                </span>
              ),
            },
            {
              header: 'Action',
              cell: (item) => (
                <Button
                  size="sm"
                  aria-label={`Help ${item.name}`}
                  onClick={() => {
                    onHelp(item.userId);
                  }}
                >
                  Help
                </Button>
              ),
            },
          ]}
        />
      )}
      {found.length <= SHOWN ? null : (
        <div>
          <Button
            aria-expanded={all}
            onClick={() => {
              setAll(!all);
            }}
          >
            {all ? 'Show fewer' : `Show all ${String(found.length)}`}
          </Button>
        </div>
      )}
    </section>
  );
}

export default function LiveClassPage() {
  const { reservationId = '' } = useParams();
  const live = useQuery(liveClassQuery(reservationId));
  const [chosen, setChosen] = useState<string | null>(null);
  const [show, setShow] = useState<Show>(null);

  if (live.isPending) {
    return <LoadingState label="Loading the live class" />;
  }
  if (live.data === undefined) {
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
        title={data.title}
        subtitle={`${span(data.startsAt, data.endsAt)}. ${
          data.running ? 'Running now. This page refreshes by itself.' : 'Not running now.'
        }`}
        actions={
          <a href="#attendance" className={buttonClass()}>
            Go to attendance
          </a>
        }
      />
      {live.isError ? (
        <p role="status" className="rounded-box bg-warn-bg px-4 py-3 text-sm text-warn">
          {`This page could not refresh. You see the class as it was at ${clock(live.dataUpdatedAt)}.`}
        </p>
      ) : null}
      <Counts live={data} show={show} onShow={setShow} />
      <Students live={data} show={show} onHelp={setChosen} />
      {student === undefined ? null : (
        <StudentActions
          key={student.userId}
          live={data}
          student={student}
          onClose={() => {
            setChosen(null);
          }}
        />
      )}
      <div className="relative">
        <AttendancePanel reservationId={data.reservationId} />
      </div>
    </>
  );
}
