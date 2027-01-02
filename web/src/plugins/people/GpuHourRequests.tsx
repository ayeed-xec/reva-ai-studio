import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { Button } from '../../ui/Button';
import { Field, TextInput } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { Pill, type PillTone } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { useToasts } from '../../ui/toasts';
import { approvalsQuery, approveGrantRequest, declineGrantRequest, type ComputeRequest } from './api';
import { RequestCard, RequestList, RequestSection } from './RequestSection';
import { dayOf, defaultExpiry, endOfDay, hoursCount, isOpen, outcome, shareName } from './gpuHours';

function openOnly(requests: ComputeRequest[]) {
  return requests.filter(isOpen);
}

function endorsement(request: ComputeRequest): { label: string; tone: PillTone } {
  if (!request.needs_support) {
    return { label: 'Asked the AI Lab directly', tone: 'neutral' };
  }
  return request.status === 'endorsed'
    ? { label: `Endorsed by ${request.endorsed_by ?? 'a teacher'}`, tone: 'ok' }
    : { label: 'Not endorsed yet', tone: 'warn' };
}

function DecisionForm({ request }: { request: ComputeRequest }) {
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
  return (
    <form
      aria-label={`Decide on ${request.student_name}'s request`}
      className="grid items-start gap-4 md:grid-cols-[8rem_11rem_minmax(0,1fr)_auto]"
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
      <div className="flex justify-end gap-2 md:pt-7.5">
        <Button
          disabled={busy}
          onClick={() => {
            decline.mutate();
          }}
        >
          {decline.isPending ? 'Declining' : 'Decline'}
        </Button>
        <Button type="submit" variant="primary" disabled={busy}>
          {approve.isPending ? 'Approving' : 'Approve'}
        </Button>
      </div>
    </form>
  );
}

function OpenRequests({ requests }: { requests: readonly ComputeRequest[] }) {
  const [chosen, setChosen] = useState<string | null>(null);
  const current = requests.find((request) => request.id === chosen) ?? requests[0];
  return (
    <RequestList label="Requests for GPU hours waiting for a decision">
      {requests.map((request) => {
        const status = endorsement(request);
        return (
          <RequestCard
            key={request.id}
            person={request.student_name}
            about={`${request.batch === null ? 'Asked' : `${request.batch}, asked`} on ${dayOf(request.requested_at)}`}
            status={<Pill tone={status.tone}>{status.label}</Pill>}
            ask={`${hoursCount(request.hours)} on a ${shareName(request.slice_gb)}`}
            reason={request.reason}
            {...(request === current
              ? {}
              : {
                  actions: (
                    <Button
                      aria-label={`Decide on ${request.student_name}'s request`}
                      onClick={() => {
                        setChosen(request.id);
                      }}
                    >
                      Decide
                    </Button>
                  ),
                })}
          >
            {request === current ? <DecisionForm request={request} /> : null}
          </RequestCard>
        );
      })}
    </RequestList>
  );
}

export function DecidedGpuHours() {
  const decided = (useQuery(approvalsQuery).data ?? []).filter((request) => !isOpen(request));
  if (decided.length === 0) {
    return null;
  }
  return (
    <Panel title="Recently decided GPU hours" flush>
      <Table
        caption="Recently decided requests for GPU hours"
        rows={decided}
        rowKey={(request) => request.id}
        columns={[
          {
            header: 'Student',
            cell: (request) => (
              <span className="grid">
                <span className="font-medium text-ink">{request.student_name}</span>
                <span className="text-muted">{`Asked for ${hoursCount(request.hours)}`}</span>
              </span>
            ),
          },
          {
            header: 'Decision',
            cell: (request) => (
              <span className="flex flex-col items-start gap-1">
                <Pill tone={request.status === 'approved' ? 'ok' : 'err'}>
                  {request.status === 'approved' ? 'Approved' : 'Declined'}
                </Pill>
                <span className="whitespace-nowrap text-muted">
                  {request.decided_at === null ? '' : dayOf(request.decided_at)}
                </span>
              </span>
            ),
          },
          { header: 'Details', cell: outcome },
        ]}
      />
    </Panel>
  );
}

export function GpuHourRequests() {
  const requests = useQuery({ ...approvalsQuery, select: openOnly });
  return (
    <RequestSection
      id="gpu-hour-requests"
      title="GPU hours"
      query={requests}
      waiting={requests.data?.length}
      lead="Hours on the bookable research GPUs. The person is told either way. Class fine-tuning needs no hours: students use the class pool during lab windows."
    >
      {(open) => <OpenRequests requests={open} />}
    </RequestSection>
  );
}
