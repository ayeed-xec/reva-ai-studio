import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { useNavigate } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button, ButtonLink } from '../../ui/Button';
import { Field, Select, TextArea, TextInput } from '../../ui/Field';
import { PageHead } from '../../ui/PageHead';
import { SplitLayout } from '../../ui/SplitLayout';
import { EmptyState } from '../../ui/states';
import { useToasts } from '../../ui/toasts';
import { boardKey, boardQuery, requestWindow, type NewWindow } from './api';
import { span } from './labels';
import { Summary } from './Summary';
import { formatClock, fromStudioInput, studioDate, studioDayAfter, toStudioInput } from '../../ui/formatDate';

const NIGHT_STARTS = 20;
const DAY_STARTS = 8;
const HOUR_MS = 60 * 60 * 1000;

export function tonight(now: Date) {
  const today = studioDate(now);
  const hour = Number(formatClock(now).slice(0, 2));
  const evening = fromStudioInput(`${today}T${String(NIGHT_STARTS)}:00`);
  const nextHour = new Date(now).setUTCMinutes(30, 0, 0);
  const start = hour < NIGHT_STARTS ? evening : nextHour <= now.getTime() ? nextHour + HOUR_MS : nextHour;
  const startInput = toStudioInput(start);
  return { start: startInput, end: `${studioDayAfter(today, 1)}T0${String(DAY_STARTS)}:00` };
}

interface WindowFormProps {
  poolShares: number;
  sending: boolean;
  failure: string | undefined;
  onSend: (window: NewWindow) => void;
}

function WindowForm({ poolShares, sending, failure, onSend }: WindowFormProps) {
  const initial = tonight(new Date());
  const [start, setStart] = useState(initial.start);
  const [end, setEnd] = useState(initial.end);
  const [shares, setShares] = useState(String(poolShares));
  const [reason, setReason] = useState('');
  const choices = Array.from({ length: Math.max(poolShares - 1, 0) }, (_, index) => String(index + 2));

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    onSend({
      starts_at: fromStudioInput(start),
      ends_at: fromStudioInput(end),
      gpu_shares: Number(shares),
      reason: reason.trim(),
    });
  }

  const ready = !Number.isNaN(Date.parse(start)) && !Number.isNaN(Date.parse(end));
  const facts = [
    { label: 'When', value: ready ? span(start, end) : 'Choose the times' },
    { label: 'GPU', value: `${shares} × 48 GB` },
  ];

  return (
    <form aria-label="Ask for whole-GPU time" onSubmit={submit}>
      <SplitLayout
        aside={
          <Summary title="Your request" facts={facts}>
            <p className="text-sm text-muted">
              An administrator decides. Once approved, queue the job while this time is open. Its time limit must end before
              the time does.
            </p>
            {failure === undefined ? null : (
              <p role="alert" className="text-sm font-medium text-err">
                {failure}
              </p>
            )}
            <div className="grid">
              <Button type="submit" variant="primary" disabled={sending}>
                {sending ? 'Sending the request' : 'Send the request'}
              </Button>
            </div>
          </Summary>
        }
      >
        <div className="flex flex-col gap-6">
          <div className="grid items-start gap-5 sm:grid-cols-2">
            <Field label="Starts" hint="Weekday nights from 20:00, or any time at the weekend.">
              {(control) => (
                <TextInput
                  {...control}
                  type="datetime-local"
                  required
                  value={start}
                  onChange={(event) => {
                    setStart(event.target.value);
                  }}
                />
              )}
            </Field>
            <Field label="Ends" hint="By 08:00 on a weekday morning.">
              {(control) => (
                <TextInput
                  {...control}
                  type="datetime-local"
                  required
                  value={end}
                  onChange={(event) => {
                    setEnd(event.target.value);
                  }}
                />
              )}
            </Field>
          </div>
          <Field label="GPU shares" hint="Each share is 48 GB of GPU memory.">
            {(control) => (
              <Select
                {...control}
                value={shares}
                options={choices.map((count) => ({ value: count, label: `${count} × 48 GB` }))}
                onChange={(event) => {
                  setShares(event.target.value);
                }}
              />
            )}
          </Field>
          <Field label="What it is for" hint="The administrator reads this, such as training a 7B model on three shares.">
            {(control) => (
              <TextArea
                {...control}
                required
                maxLength={500}
                value={reason}
                onChange={(event) => {
                  setReason(event.target.value);
                }}
              />
            )}
          </Field>
        </div>
      </SplitLayout>
    </form>
  );
}

export default function WholeGpuRequestPage() {
  const board = useQuery(boardQuery);
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const show = useToasts((state) => state.show);
  const send = useMutation({
    mutationFn: requestWindow,
    onSuccess: async () => {
      show('Request sent. Once it is approved, queue the larger job while that time is open.', 'ok');
      await queryClient.invalidateQueries({ queryKey: boardKey });
      await navigate('/experiments');
    },
  });

  return (
    <>
      <PageHead
        title="Ask for whole-GPU time"
        subtitle="For jobs that need more than one GPU share, at night or at the weekend."
      />
      <QueryStatus query={board} loading="Loading the GPU pool" failure="The GPU pool could not be loaded">
        {(choices) => choices.pool_shares < 2 ? (
          <EmptyState
            title="Jobs can use one GPU share here"
            detail="The training pool has one share, so there is no larger time to ask for."
            action={<ButtonLink to="/experiments">Back to training jobs</ButtonLink>}
          />
        ) : (
          <WindowForm
            poolShares={choices.pool_shares}
            sending={send.isPending}
            failure={send.error?.message}
            onSend={(window) => {
              send.mutate(window);
            }}
          />
        )}
      </QueryStatus>
    </>
  );
}
