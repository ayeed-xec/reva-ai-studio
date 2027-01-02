import { useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { Dialog, DialogActions } from '../../ui/Dialog';
import { Field, TextInput } from '../../ui/Field';
import { useToasts } from '../../ui/toasts';
import { blockTime, toIso } from './api';

export function BlockTimeDialog({ onClose }: { onClose: () => void }) {
  const client = useQueryClient();
  const show = useToasts((state) => state.show);
  const [from, setFrom] = useState('');
  const [to, setTo] = useState('');
  const [reason, setReason] = useState('');
  const [error, setError] = useState<string | null>(null);
  const [busy, setBusy] = useState(false);

  async function onSubmit(event: FormEvent) {
    event.preventDefault();
    setError(null);
    if (from === '' || to === '' || reason.trim() === '') {
      setError('Give a start, an end and a reason for the block.');
      return;
    }
    setBusy(true);
    try {
      await blockTime({ startsAt: toIso(from), endsAt: toIso(to), reason });
      await client.invalidateQueries({ queryKey: ['planner', 'calendar'] });
      show('The time is blocked.', 'ok');
      onClose();
    } catch (failure) {
      setError(failure instanceof Error ? failure.message : 'The block failed.');
      setBusy(false);
    }
  }

  return (
    <Dialog title="Block time" onClose={onClose} wide>
      <form aria-label="Block time" onSubmit={(event) => void onSubmit(event)} className="flex flex-col gap-5">
        <div className="grid gap-5 sm:grid-cols-2">
          <Field label="Block from">
            {(control) => (
              <TextInput
                {...control}
                type="datetime-local"
                value={from}
                onChange={(event) => {
                  setFrom(event.target.value);
                }}
              />
            )}
          </Field>
          <Field label="Block until">
            {(control) => (
              <TextInput
                {...control}
                type="datetime-local"
                value={to}
                onChange={(event) => {
                  setTo(event.target.value);
                }}
              />
            )}
          </Field>
        </div>
        <Field label="Reason" hint="For example a holiday or maintenance. Kept in the audit log.">
          {(control) => (
            <TextInput
              {...control}
              value={reason}
              onChange={(event) => {
                setReason(event.target.value);
              }}
            />
          )}
        </Field>
        {error === null ? null : (
          <p role="alert" className="text-sm text-err">
            {error}
          </p>
        )}
        <DialogActions>
          <Button onClick={onClose}>Cancel</Button>
          <Button type="submit" variant="primary" busy={busy}>
            Block this time
          </Button>
        </DialogActions>
      </form>
    </Dialog>
  );
}
