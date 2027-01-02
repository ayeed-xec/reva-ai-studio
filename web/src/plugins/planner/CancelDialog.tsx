import { useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { Dialog, DialogActions } from '../../ui/Dialog';
import { Field, TextArea } from '../../ui/Field';
import { useToasts } from '../../ui/toasts';
import { cancelReservation, type Reservation } from './api';
import { span } from './moments';

interface CancelDialogProps {
  item: Reservation;
  series?: readonly Reservation[];
  detail: string;
  onClose: () => void;
}

export function CancelDialog({ item, series = [], detail, onClose }: CancelDialogProps) {
  const client = useQueryClient();
  const show = useToasts((state) => state.show);
  const [reason, setReason] = useState('');
  const [all, setAll] = useState(false);
  const [error, setError] = useState<string | undefined>(undefined);
  const [busy, setBusy] = useState(false);

  async function onSubmit(event: FormEvent) {
    event.preventDefault();
    if (reason.trim() === '') {
      setError('Write a short reason first.');
      return;
    }
    setBusy(true);
    setError(undefined);
    const wanted = all ? series : [item];
    let done = 0;
    try {
      for (const booking of wanted) {
        await cancelReservation(booking.id, reason.trim());
        done += 1;
      }
      show(wanted.length === 1 ? `${item.title} is cancelled.` : `${String(done)} bookings are cancelled.`, 'ok');
      onClose();
    } catch (failure) {
      const why = failure instanceof Error ? failure.message : 'The booking could not be cancelled.';
      setError(done === 0 ? why : `${String(done)} of ${String(wanted.length)} were cancelled, then it stopped. ${why}`);
      setBusy(false);
    } finally {
      await client.invalidateQueries({ queryKey: ['planner'] });
    }
  }

  return (
    <Dialog title={`Cancel ${item.title}?`} description={`${span(item.startsAt, item.endsAt)}. ${detail}`} onClose={onClose}>
      <form className="flex flex-col gap-4" noValidate onSubmit={(event) => void onSubmit(event)}>
        <Field label="Reason" error={error}>
          {(control) => (
            <TextArea
              {...control}
              value={reason}
              onChange={(event) => {
                setReason(event.target.value);
              }}
            />
          )}
        </Field>
        {series.length < 2 ? null : (
          <label className="flex items-center gap-2.5 text-sm text-text">
            <input
              type="checkbox"
              className="size-4 accent-action"
              checked={all}
              onChange={(event) => {
                setAll(event.target.checked);
              }}
            />
            {`Cancel all ${String(series.length)} weeks of this lab still to come`}
          </label>
        )}
        <DialogActions>
          <Button onClick={onClose}>Keep it</Button>
          <Button type="submit" variant="danger" busy={busy}>
            {all ? 'Cancel all weeks' : 'Cancel booking'}
          </Button>
        </DialogActions>
      </form>
    </Dialog>
  );
}
