import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { Field, TextInput } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { Pill, type PillTone } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { useToasts } from '../../ui/toasts';
import { approvalsQuery, approveGrantRequest, declineGrantRequest, type ComputeRequest } from './api';
import { dayOf, defaultExpiry, endOfDay, hoursCount, isOpen, outcome, shareName } from './gpuHours';

function endorsement(request: ComputeRequest): { label: string; tone: PillTone } {
  return request.status === 'endorsed'
    ? { label: `Endorsed by ${request.endorsed_by ?? 'a teacher'}`, tone: 'ok' }
    : { label: 'Not endorsed yet', tone: 'warn' };
}

function Decision({ request }: { request: ComputeRequest }) {
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const [hours, setHours] = useState(String(request.hours));
  const [expires, setExpires] = useState(defaultExpiry);
  const [note, setNote] = useState('');
  const done = async (message: string) => {
    await queryClient.invalidateQueries({ queryKey: approvalsQuery.queryKey });
    show(message, 'ok');
  };
  const approve = useMutation({
    mutationFn: () =>
      approveGrantRequest(request.id, {
        hours: Number(hours),
        expires_at: endOfDay(expires),
        note: note.trim() === '' ? null : note.trim(),
      }),
    onSuccess: () => done(`Approved ${hoursCount(Number(hours))} for ${request.student_name}. They have been told.`),
  });
  const decline = useMutation({
    mutationFn: () => declineGrantRequest(request.id, note.trim() === '' ? null : note.trim()),
    onSuccess: () => done(`Declined ${request.student_name}'s request. They have been told.`),
  });
  const busy = approve.isPending || decline.isPending;
  const failure = approve.error?.message ?? decline.error?.message;
  const status = endorsement(request);
  return (
    <li className="rounded-box border border-line p-3">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <h3 className="text-base font-semibold text-ink">
          {request.student_name}
          {request.batch === null ? '' : `, ${request.batch}`}
        </h3>
        <Pill tone={status.tone}>{status.label}</Pill>
      </div>
      <p className="mt-1 text-sm text-text">
        Asked on {dayOf(request.requested_at)} for {hoursCount(request.hours)} on a {shareName(request.slice_gb)}: {request.reason}
      </p>
      <form
        aria-label={`Decide on ${request.student_name}'s request`}
        className="mt-3 grid gap-3 md:grid-cols-[1fr_1fr_2fr_auto] md:items-end"
        onSubmit={(event) => {
          event.preventDefault();
          approve.mutate();
        }}
      >
        <Field label="Hours to give">
          {(control) => (
            <TextInput
              {...control}
              type="number"
              min={1}
              max={200}
              required
              value={hours}
              onChange={(event) => {
                setHours(event.target.value);
              }}
            />
          )}
        </Field>
        <Field label="Use them before">
          {(control) => (
            <TextInput
              {...control}
              type="date"
              required
              value={expires}
              onChange={(event) => {
                setExpires(event.target.value);
              }}
            />
          )}
        </Field>
        <Field label="Note for the student (optional)" error={failure}>
          {(control) => (
            <TextInput
              {...control}
              value={note}
              onChange={(event) => {
                setNote(event.target.value);
              }}
            />
          )}
        </Field>
        <div className="flex gap-2">
          <Button type="submit" variant="primary" disabled={busy}>
            {approve.isPending ? 'Approving' : 'Approve'}
          </Button>
          <Button
            disabled={busy}
            onClick={() => {
              decline.mutate();
            }}
          >
            {decline.isPending ? 'Declining' : 'Decline'}
          </Button>
        </div>
      </form>
    </li>
  );
}

function Decided({ requests }: { requests: readonly ComputeRequest[] }) {
  return (
    <Panel title="Recently decided" flush>
      <Table
        caption="Recently decided requests for GPU hours"
        rows={requests}
        rowKey={(request) => request.id}
        columns={[
          { header: 'Student', cell: (request) => request.student_name },
          { header: 'Asked for', cell: (request) => hoursCount(request.hours), numeric: true },
          {
            header: 'Decision',
            cell: (request) => (
              <Pill tone={request.status === 'approved' ? 'ok' : 'err'}>
                {request.status === 'approved' ? 'Approved' : 'Declined'}
              </Pill>
            ),
          },
          { header: 'Details', cell: outcome },
          { header: 'Decided on', cell: (request) => (request.decided_at === null ? '' : dayOf(request.decided_at)) },
        ]}
      />
    </Panel>
  );
}

export function GpuHourRequests() {
  const requests = useQuery(approvalsQuery);
  return (
    <section aria-labelledby="gpu-hour-requests" className="grid gap-3">
      <div>
        <h2 id="gpu-hour-requests" className="text-base font-semibold text-ink">
          GPU hours
        </h2>
        <p className="text-sm text-muted">
          Requests for hours on the bookable research GPUs. Choose how many hours to give and the date they must be used
          by, or decline with a note. The person who asked is told either way. Students do not need hours for class
          fine-tuning: they use the class pool during lab windows.
        </p>
      </div>
      <QueryStatus query={requests} loading="Loading requests" failure="The requests could not be loaded">
        {(list) => {
          const open = list.filter(isOpen);
          const decided = list.filter((request) => !isOpen(request));
          return (
            <div className="grid gap-4">
              <Panel title="Waiting for a decision">
                {open.length === 0 ? (
                  <EmptyState
                    title="Nothing is waiting"
                    detail="New requests appear here. There is nothing for you to do right now."
                  />
                ) : (
                  <ul className="grid gap-3">
                    {open.map((request) => (
                      <Decision key={request.id} request={request} />
                    ))}
                  </ul>
                )}
              </Panel>
              {decided.length === 0 ? null : <Decided requests={decided} />}
            </div>
          );
        }}
      </QueryStatus>
    </section>
  );
}
