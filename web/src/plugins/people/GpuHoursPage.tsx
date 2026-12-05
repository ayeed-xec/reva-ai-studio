import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button, ButtonLink } from '../../ui/Button';
import { Field, Select, TextArea, TextInput } from '../../ui/Field';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { EmptyState } from '../../ui/states';
import { useToasts } from '../../ui/toasts';
import { Table } from '../../ui/Table';
import { bookableSizesQuery, myGrantsQuery, submitGrantRequest, type ComputeRequest, type MyGrants } from './api';
import { dayOf, hoursCount, hoursLeft, isOpen, outcome, shareName, studentStatus } from './gpuHours';
import { useAudience } from '../../shell/audience';

const shareChoices = [
  { value: '24', label: 'Standard (24 GB): fine for most projects' },
  { value: '48', label: 'Large (48 GB): only for bigger models' },
] as const;

function bookableShares(sizes: readonly number[] | undefined) {
  if (sizes === undefined) {
    return shareChoices;
  }
  return shareChoices.filter((choice) => sizes.some((size) => size >= Number(choice.value)));
}

function Balance({ grants, student }: { grants: MyGrants; student: boolean }) {
  const { remaining_minutes: left, next_expiry: expiry } = grants.balance;
  return (
    <Panel title="Your GPU hours">
      <p className="text-xl font-semibold text-ink">{left === 0 ? 'No hours left' : `${hoursLeft(left)} left`}</p>
      <p className="mt-1 text-sm text-muted">
        {left === 0
          ? student
            ? 'You only need hours for project work outside class. Ask for hours below.'
            : 'Ask for hours below. You can book a GPU as soon as the AI Lab administrators approve them.'
          : `Use them before ${expiry === null ? 'they run out' : dayOf(expiry)}. Hours you do not use by then are lost.`}
      </p>
      {left === 0 || student ? null : (
        <div className="mt-3">
          <ButtonLink to="/research" variant="primary">
            Book a GPU
          </ButtonLink>
        </div>
      )}
    </Panel>
  );
}

function RequestForm({ student }: { student: boolean }) {
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const [hours, setHours] = useState('5');
  const sizes = useQuery(bookableSizesQuery);
  const shares = bookableShares(sizes.data?.sizes_gb);
  const [chosen, setShare] = useState<string>();
  const share =
    chosen !== undefined && shares.some((choice) => choice.value === chosen) ? chosen : (shares.at(0)?.value ?? '24');
  const [reason, setReason] = useState('');
  const send = useMutation({
    mutationFn: () =>
      submitGrantRequest({ hours: Number(hours), slice_gb: share === '48' ? 48 : 24, reason: reason.trim() }),
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: myGrantsQuery.queryKey });
      setReason('');
      show(
        student
          ? 'Request sent. Your teacher and the AI Lab administrators will decide.'
          : 'Request sent. The AI Lab administrators will decide.',
        'ok',
      );
    },
  });

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    send.mutate();
  }

  return (
    <Panel title="Ask for GPU hours">
      <form aria-label="Ask for GPU hours" onSubmit={submit} className="grid gap-3 md:max-w-xl">
        <Field label="How many hours do you need?" hint="Whole hours, from 1 to 100.">
          {(control) => (
            <TextInput
              {...control}
              type="number"
              min={1}
              max={100}
              required
              value={hours}
              onChange={(event) => {
                setHours(event.target.value);
              }}
            />
          )}
        </Field>
        <Field label="Which GPU share?">
          {(control) => (
            <Select
              {...control}
              options={shares}
              value={share}
              onChange={(event) => {
                setShare(event.target.value);
              }}
            />
          )}
        </Field>
        <Field
          label="What are the hours for?"
          hint={
            student
              ? 'One or two sentences. Your teacher and the AI Lab administrators read this.'
              : 'One or two sentences. The AI Lab administrators read this.'
          }
          error={send.error?.message}
        >
          {(control) => (
            <TextArea
              {...control}
              required
              value={reason}
              onChange={(event) => {
                setReason(event.target.value);
              }}
            />
          )}
        </Field>
        <div>
          <Button type="submit" variant="primary" disabled={send.isPending}>
            {send.isPending ? 'Sending request' : 'Send request'}
          </Button>
        </div>
      </form>
    </Panel>
  );
}

function Waiting({ request }: { request: ComputeRequest }) {
  return (
    <Panel title="Ask for GPU hours">
      <p className="text-sm text-text">
        Your request for {hoursCount(request.hours)} is waiting for an answer:{' '}
        {studentStatus(request).label.toLowerCase()}. You can ask again once it is decided.
      </p>
    </Panel>
  );
}

function Requests({ requests }: { requests: readonly ComputeRequest[] }) {
  return (
    <Panel title="Your requests" flush={requests.length > 0}>
      {requests.length === 0 ? (
        <EmptyState
          title="You have not asked for hours yet"
          detail="Fill in the form above and press Send request. The answer appears here."
        />
      ) : (
        <Table
          caption="Your requests for GPU hours"
          rows={requests}
          rowKey={(request) => request.id}
          columns={[
            { header: 'Asked on', cell: (request) => dayOf(request.requested_at) },
            { header: 'Hours', cell: (request) => hoursCount(request.hours), numeric: true },
            { header: 'GPU share', cell: (request) => shareName(request.slice_gb) },
            {
              header: 'Answer',
              cell: (request) => {
                const status = studentStatus(request);
                return <Pill tone={status.tone}>{status.label}</Pill>;
              },
            },
            { header: 'Details', cell: outcome },
          ]}
        />
      )}
    </Panel>
  );
}

export default function GpuHoursPage() {
  const grants = useQuery(myGrantsQuery);
  const student = useAudience() === 'student';
  return (
    <>
      <PageHead
        title="Ask for GPU time"
        subtitle={
          student
            ? 'Ask for GPU time for approved project work. Your teacher adds their support, then the AI Lab administrators decide how many hours you get.'
            : 'Ask for GPU time for your research. The AI Lab administrators decide how many hours you get.'
        }
      />
      <QueryStatus query={grants} loading="Loading your GPU hours" failure="Your GPU hours could not be loaded">
        {(mine) => {
          const open = mine.requests.find(isOpen);
          return (
            <div className="mt-4 grid gap-4">
              <Balance grants={mine} student={student} />
              {open === undefined ? <RequestForm student={student} /> : <Waiting request={open} />}
              <Requests requests={mine.requests} />
            </div>
          );
        }}
      </QueryStatus>
    </>
  );
}
