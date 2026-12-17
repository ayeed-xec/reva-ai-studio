import { useQuery, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { ReasonDialog } from '../../ui/Dialog';
import { Field, TextInput } from '../../ui/Field';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Table } from '../../ui/Table';
import { LabPlanDialog } from './LabPlanDialog';
import { EmptyState } from '../../ui/states';
import {
  blockTime,
  calendarQuery,
  decide,
  kindLabels,
  stateLabels,
  toIso,
  type Reservation,
} from './api';

function mondayOf(day: Date): Date {
  const start = new Date(day);
  start.setHours(0, 0, 0, 0);
  start.setDate(start.getDate() - ((start.getDay() + 6) % 7));
  return start;
}

const week = 7 * 24 * 3600 * 1000;

export default function CalendarPage() {
  const client = useQueryClient();
  const [from, setFrom] = useState(() => mondayOf(new Date()));
  const to = new Date(from.getTime() + week);
  const calendar = useQuery(
    calendarQuery(from.toISOString(), to.toISOString()),
  );
  const [blockFrom, setBlockFrom] = useState('');
  const [blockTo, setBlockTo] = useState('');
  const [blockReason, setBlockReason] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [declining, setDeclining] = useState<Reservation | null>(null);
  const [planning, setPlanning] = useState<Reservation | null>(null);

  async function refresh() {
    await client.invalidateQueries({ queryKey: ['planner', 'calendar'] });
  }

  async function onBlock(event: FormEvent) {
    event.preventDefault();
    setError(null);
    if (blockFrom === '' || blockTo === '' || blockReason.trim() === '') {
      setError('Give a start, an end and a reason for the block.');
      return;
    }
    try {
      await blockTime({
        startsAt: toIso(blockFrom),
        endsAt: toIso(blockTo),
        reason: blockReason,
      });
      setBlockReason('');
      await refresh();
    } catch (failure) {
      setError(
        failure instanceof Error ? failure.message : 'The block failed.',
      );
    }
  }

  async function onDecide(
    reservation: Reservation,
    approve: boolean,
    reason = '',
  ) {
    setError(null);
    try {
      await decide(reservation.id, approve, reason);
      await refresh();
    } catch (failure) {
      setError(
        failure instanceof Error ? failure.message : 'The decision failed.',
      );
    }
  }

  return (
    <>
      <PageHead
        title="GPU calendar"
        subtitle="Every lab, practice and personal reservation and blocked time in one week view."
        actions={
          <div className="flex flex-wrap items-center gap-2">
            <Button
              onClick={() => {
                setFrom(new Date(from.getTime() - week));
              }}
            >
              Previous week
            </Button>
            <Button
              variant="ghost"
              onClick={() => {
                setFrom(mondayOf(new Date()));
              }}
            >
              This week
            </Button>
            <Button
              onClick={() => {
                setFrom(new Date(from.getTime() + week));
              }}
            >
              Next week
            </Button>
          </div>
        }
      />
      {error === null ? null : (
        <p role="alert" className="text-sm text-err">
          {error}
        </p>
      )}
      <h2 className="text-md font-semibold text-ink">
        Week of {from.toLocaleDateString()}
      </h2>
      <QueryStatus
        query={calendar}
        loading="Loading the GPU calendar"
        failure="The GPU calendar could not be loaded"
      >
        {(list) =>
          list.length === 0 ? (
            <EmptyState
              title="Nothing on the calendar this week"
              detail={`No labs, practice, reservations or blocked time in the week of ${from.toLocaleDateString()}.`}
            />
          ) : (
            <Table
              caption={`Week of ${from.toLocaleDateString()}`}
              rows={list}
              rowKey={(item) => item.id}
              columns={[
                {
                  header: 'When',
                  cell: (item) => new Date(item.startsAt).toLocaleString(),
                },
                {
                  header: 'Until',
                  cell: (item) => new Date(item.endsAt).toLocaleTimeString(),
                },
                { header: 'Kind', cell: (item) => kindLabels[item.kind] },
                { header: 'Title', cell: (item) => item.title },
                { header: 'State', cell: (item) => stateLabels[item.state] },
                {
                  header: 'GPU minutes',
                  cell: (item) =>
                    `${String(item.gpuMinutesNeeded)} of ${String(item.gpuMinutesOffered)}`,
                },
                {
                  header: 'Decision',
                  cell: (item) => (
                    <div className="flex flex-wrap gap-1.5">
                      {item.kind === 'lab' &&
                      (item.state === 'requested' ||
                        item.state === 'confirmed') ? (
                        <Button
                          size="sm"
                          onClick={() => {
                            setPlanning(item);
                          }}
                        >
                          Plan {item.title}
                        </Button>
                      ) : null}
                      {item.state === 'requested' ? (
                        <>
                          <Button
                            size="sm"
                            variant="primary"
                            onClick={() => void onDecide(item, true)}
                          >
                            Approve {item.title}
                          </Button>
                          <Button
                            size="sm"
                            onClick={() => {
                              setDeclining(item);
                            }}
                          >
                            Decline {item.title}
                          </Button>
                        </>
                      ) : null}
                    </div>
                  ),
                },
              ]}
            />
          )
        }
      </QueryStatus>
      {declining === null ? null : (
        <ReasonDialog
          title={`Decline ${declining.title}?`}
          label="Why is this declined?"
          hint="The person who asked sees this note."
          confirm="Decline"
          required={false}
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
      {planning === null ? null : (
        <LabPlanDialog
          id={planning.id}
          title={planning.title}
          onClose={() => {
            setPlanning(null);
          }}
        />
      )}
      <Panel title="Block time">
        <form
          onSubmit={(event) => void onBlock(event)}
          className="grid max-w-xl gap-3"
        >
          <Field label="Block from">
            {(control) => (
              <TextInput
                {...control}
                type="datetime-local"
                value={blockFrom}
                onChange={(event) => {
                  setBlockFrom(event.target.value);
                }}
              />
            )}
          </Field>
          <Field label="Block until">
            {(control) => (
              <TextInput
                {...control}
                type="datetime-local"
                value={blockTo}
                onChange={(event) => {
                  setBlockTo(event.target.value);
                }}
              />
            )}
          </Field>
          <Field
            label="Reason"
            hint="Holiday, maintenance or another reason; it is kept in the audit log."
          >
            {(control) => (
              <TextInput
                {...control}
                value={blockReason}
                onChange={(event) => {
                  setBlockReason(event.target.value);
                }}
              />
            )}
          </Field>
          <div>
            <Button type="submit" variant="primary">
              Block this time
            </Button>
          </div>
        </form>
      </Panel>
    </>
  );
}
