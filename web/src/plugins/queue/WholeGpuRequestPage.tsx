import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { useNavigate } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { Field, Select, TextArea, TextInput } from '../../ui/Field';
import { PageHead } from '../../ui/PageHead';
import { useToasts } from '../../ui/toasts';
import { boardKey, boardQuery, requestWindow, type NewWindow } from './api';

const NIGHT_STARTS = 20;
const DAY_STARTS = 8;

function localInput(date: Date) {
  const pad = (value: number) => String(value).padStart(2, '0');
  return `${String(date.getFullYear())}-${pad(date.getMonth() + 1)}-${pad(date.getDate())}T${pad(date.getHours())}:${pad(date.getMinutes())}`;
}

export function tonight(now: Date) {
  const start = new Date(now);
  start.setMinutes(0, 0, 0);
  if (now.getHours() < NIGHT_STARTS) {
    start.setHours(NIGHT_STARTS);
  } else {
    start.setHours(now.getHours() + 1);
  }
  const end = new Date(start);
  end.setDate(end.getDate() + 1);
  end.setHours(DAY_STARTS);
  return { start: localInput(start), end: localInput(end) };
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
      starts_at: new Date(start).toISOString(),
      ends_at: new Date(end).toISOString(),
      gpu_shares: Number(shares),
      reason: reason.trim(),
    });
  }

  return (
    <form aria-label="Ask for a whole-GPU window" onSubmit={submit} className="flex max-w-xl flex-col gap-4">
      <div className="grid grid-cols-2 gap-4">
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
      <Field label="What it is for" hint="The administrator reads this, such as training a 7B model on all four shares.">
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
      {failure === undefined ? null : (
        <p role="alert" className="text-sm font-medium text-err">
          {failure}
        </p>
      )}
      <div>
        <Button type="submit" variant="primary" disabled={sending}>
          {sending ? 'Sending the request' : 'Send the request'}
        </Button>
      </div>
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
      show('Request sent. You can queue larger jobs once an administrator approves it.', 'ok');
      await queryClient.invalidateQueries({ queryKey: boardKey });
      await navigate('/experiments');
    },
  });

  return (
    <>
      <PageHead
        title="Ask for a whole-GPU window"
        subtitle="Jobs that need more than one GPU share run at night or at the weekend, once an administrator approves the time."
      />
      <QueryStatus query={board} loading="Loading the GPU pool" failure="The GPU pool could not be loaded">
        {(choices) => (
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
