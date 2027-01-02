import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { ReasonDialog } from '../../ui/Dialog';
import { Icon } from '../../ui/Icon';
import { PageHead } from '../../ui/PageHead';
import { studioDayAfter } from '../../ui/formatDate';
import { BlockTimeDialog } from './BlockTimeDialog';
import { CancelDialog } from './CancelDialog';
import { LabPlanDialog } from './LabPlanDialog';
import { WeekView } from './WeekView';
import { useToasts } from '../../ui/toasts';
import { calendarQuery, decide, kindLabels, type Reservation } from './api';
import { dayStart, mondayOf, span, weekRange } from './moments';

interface WaitingProps {
  busy: boolean;
  items: readonly Reservation[];
  onPlan: (item: Reservation) => void;
  onApprove: (item: Reservation) => void;
  onDecline: (item: Reservation) => void;
}

function Waiting({ busy, items, onPlan, onApprove, onDecline }: WaitingProps) {
  return (
    <section className="flex flex-col gap-3">
      <h2 className="text-lg font-medium tracking-tight text-ink">Waiting for approval</h2>
      <ul aria-label="Waiting for approval" className="flex flex-col gap-2">
        {items.map((item, index) => (
          <li
            key={item.id}
            className="flex flex-wrap items-center justify-between gap-x-6 gap-y-3 rounded-lg bg-bg px-6 py-4 shadow-cell"
          >
            <div className="flex min-w-0 flex-col gap-0.5">
              <p className="text-base font-medium text-ink">{item.title}</p>
              <p className="text-sm text-muted">{`${kindLabels[item.kind]}, ${span(item.startsAt, item.endsAt)}`}</p>
              <p className="text-sm text-muted">
                {`Needs ${String(item.gpuMinutesNeeded)} of ${String(item.gpuMinutesOffered)} GPU minutes`}
              </p>
            </div>
            <div className="flex flex-wrap gap-2">
              {item.kind === 'lab' ? (
                <Button
                  variant="ghost"
                  aria-label={`Plan ${item.title}`}
                  onClick={() => {
                    onPlan(item);
                  }}
                >
                  Plan
                </Button>
              ) : null}
              <Button
                aria-label={`Decline ${item.title}`}
                disabled={busy}
                onClick={() => {
                  onDecline(item);
                }}
              >
                Decline
              </Button>
              <Button
                variant={index === 0 ? 'primary' : 'secondary'}
                aria-label={`Approve ${item.title}`}
                disabled={busy}
                onClick={() => {
                  onApprove(item);
                }}
              >
                Approve
              </Button>
            </div>
          </li>
        ))}
      </ul>
    </section>
  );
}

export default function CalendarPage() {
  const client = useQueryClient();
  const [monday, setMonday] = useState(() => mondayOf(new Date()));
  const calendar = useQuery(
    calendarQuery(dayStart(monday).toISOString(), dayStart(studioDayAfter(monday, 7)).toISOString()),
  );
  const show = useToasts((state) => state.show);
  const [busy, setBusy] = useState(false);
  const [cancelling, setCancelling] = useState<Reservation | null>(null);
  const [blocking, setBlocking] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const [declining, setDeclining] = useState<Reservation | null>(null);
  const [planning, setPlanning] = useState<Reservation | null>(null);

  async function onDecide(reservation: Reservation, approve: boolean, reason = '') {
    setError(null);
    setBusy(true);
    try {
      await decide(reservation.id, approve, reason);
      show(`${reservation.title} was ${approve ? 'approved' : 'declined'}.`, 'ok');
      await client.invalidateQueries({ queryKey: ['planner', 'calendar'] });
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : 'The decision failed.');
    } finally {
      setBusy(false);
    }
  }

  return (
    <>
      <PageHead
        title="GPU calendar"
        subtitle="Labs, practice, personal use and blocked time."
        actions={
          <Button
            onClick={() => {
              setBlocking(true);
            }}
          >
            Block time
          </Button>
        }
      />
      {error === null ? null : (
        <p role="alert" className="rounded-box bg-err-bg px-4 py-3 text-sm text-err">
          {error}
        </p>
      )}
      <div className="flex flex-wrap items-center justify-between gap-3">
        <h2 aria-live="polite" className="text-lg font-medium tracking-tight text-ink">
          {weekRange(monday)}
        </h2>
        <div className="flex items-center gap-2">
          <Button
            size="sm"
            aria-label="Previous week"
            title="Previous week"
            onClick={() => {
              setMonday(studioDayAfter(monday, -7));
            }}
          >
            <Icon name="back" size={16} />
          </Button>
          <Button
            size="sm"
            onClick={() => {
              setMonday(mondayOf(new Date()));
            }}
          >
            This week
          </Button>
          <Button
            size="sm"
            aria-label="Next week"
            title="Next week"
            onClick={() => {
              setMonday(studioDayAfter(monday, 7));
            }}
          >
            <Icon name="next" size={16} />
          </Button>
        </div>
      </div>
      <QueryStatus
        query={calendar}
        loading="Loading the GPU calendar"
        failure="The GPU calendar could not be loaded"
      >
        {(list) => {
          const waiting = list.filter((item) => item.state === 'requested');
          return (
            <>
              {waiting.length === 0 ? null : (
                <Waiting
                  busy={busy}
                  items={waiting}
                  onPlan={setPlanning}
                  onDecline={setDeclining}
                  onApprove={(item) => void onDecide(item, true)}
                />
              )}
              {list.length === 0 ? (
                <h3 className="text-base font-normal text-muted">Nothing on the calendar this week</h3>
              ) : null}
              <WeekView monday={monday} items={list} onPlan={setPlanning} onCancel={setCancelling} />
            </>
          );
        }}
      </QueryStatus>
      {blocking ? (
        <BlockTimeDialog
          onClose={() => {
            setBlocking(false);
          }}
        />
      ) : null}
      {declining === null ? null : (
        <ReasonDialog
          title={`Decline ${declining.title}?`}
          label="Why is this declined?"
          hint="The person who asked sees this note."
          confirm="Decline"
          onClose={() => {
            setDeclining(null);
          }}
          onConfirm={(reason) => {
            const reservation = declining;
            setDeclining(null);
            void onDecide(reservation, false, reason);
          }}
        />
      )}
      {cancelling === null ? null : (
        <CancelDialog
          item={cancelling}
          detail={cancelling.kind === 'block' ? 'The GPU opens again for booking.' : 'The people affected are told, with your reason.'}
          onClose={() => {
            setCancelling(null);
          }}
        />
      )}
      {planning === null ? null : (
        <LabPlanDialog
          id={planning.id}
          title={planning.title}
          onClose={() => {
            setPlanning(null);
          }}
        />
      )}
    </>
  );
}
