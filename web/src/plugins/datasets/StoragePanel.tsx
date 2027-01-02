import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { Field, TextArea, TextInput } from '../../ui/Field';
import { Meter } from '../../ui/Meter';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { useToasts } from '../../ui/toasts';
import { askForStorage, datasetsKey, size, type Storage } from './api';

function AskForMore({ onDone }: { onDone: () => void }) {
  const [gib, setGib] = useState('10');
  const [reason, setReason] = useState('');
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const ask = useMutation({
    mutationFn: () => askForStorage(Number(gib), reason.trim()),
    onSuccess: async () => {
      show('Your request is with the AI Lab administrators. You will see their answer here.', 'ok');
      await queryClient.invalidateQueries({ queryKey: datasetsKey });
      onDone();
    },
  });

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    ask.mutate();
  }

  return (
    <form aria-label="Ask for more storage" onSubmit={submit} className="mt-4 flex max-w-xl flex-col gap-5">
      <Field label="Extra storage in GB" hint="On top of what you have now. At most 1000 GB.">
        {(control) => (
          <TextInput
            {...control}
            type="number"
            min={1}
            max={1000}
            required
            value={gib}
            onChange={(event) => {
              setGib(event.target.value);
            }}
          />
        )}
      </Field>
      <Field label="What it is for" hint="For example: the image set for my final-year project.">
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
      {ask.error === null ? null : (
        <p role="alert" className="text-sm font-medium text-err">
          {ask.error.message}
        </p>
      )}
      <div className="flex gap-2">
        <Button type="submit" disabled={ask.isPending}>
          {ask.isPending ? 'Sending the request' : 'Send the request'}
        </Button>
        <Button variant="ghost" onClick={onDone}>Cancel</Button>
      </div>
    </form>
  );
}

const requestTones = { pending: 'info', approved: 'ok', declined: 'err' } as const;
const requestLabels = { pending: 'Waiting for a decision', approved: 'Approved', declined: 'Declined' } as const;

export function StoragePanel({ storage }: { storage: Storage }) {
  const [asking, setAsking] = useState(false);
  const waiting = storage.requests.some((request) => request.status === 'pending');
  const latest = storage.requests.at(0);
  return (
    <Panel
      title="Your storage"
      actions={
        asking || waiting ? null : (
          <Button
            onClick={() => {
              setAsking(true);
            }}
          >
            Ask for more storage
          </Button>
        )
      }
    >
      <div className="flex flex-col gap-3 text-sm">
        <p>
          You use <strong>{size(storage.used_bytes)}</strong> of <strong>{size(storage.limit_bytes)}</strong>.
          {storage.extra_gib > 0 ? ` That includes ${String(storage.extra_gib)} GB an administrator added.` : ''}
        </p>
        <Meter label="Storage used" value={storage.used_bytes} max={storage.limit_bytes} />
        <p className="text-xs text-muted">One file can be at most {size(storage.max_file_bytes)}.</p>
        {latest === undefined ? null : (
          <p className="flex flex-wrap items-center gap-2">
            Your request for {String(latest.requested_gib)} GB: <Pill tone={requestTones[latest.status]}>{requestLabels[latest.status]}</Pill>
            {latest.note === null ? null : <span className="text-muted">{latest.note}</span>}
          </p>
        )}
        {asking ? (
          <AskForMore
            onDone={() => {
              setAsking(false);
            }}
          />
        ) : null}
      </div>
    </Panel>
  );
}
