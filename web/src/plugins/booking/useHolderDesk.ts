import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { StudioApiError } from '../../api/client';
import { useToasts } from '../../ui/toasts';
import { boardQuery, holderDeskApi, type Booking, type BookingAction, type BookingPool } from './api';
import { borrowedNote, duration, slotSummary } from './format';

export function refusalMessage(error: Error): string {
  return error instanceof StudioApiError
    ? error.message
    : 'The studio could not be reached. Check your network connection, then try again.';
}

function actedMessage(action: BookingAction, booking: Booking): string {
  const slice = booking.slice_id ?? 'your slice';
  switch (action) {
    case 'check-in':
      return booking.session_started_at === null
        ? `Checked in to ${slice}. The cluster has not started your session yet; the studio retries every minute.`
        : `Checked in to ${slice}. Your session is starting on the GPU.`;
    case 'release':
      return `Released ${slice}. ${duration(booking.minutes_held ?? 0)} of GPU time was charged.`;
    case 'cancel':
      return booking.slice_id === null ? 'You have left standby.' : `Cancelled ${slotSummary(booking)}.`;
  }
}

interface Act {
  id: string;
  action: BookingAction;
}

export function useHolderDesk(pool: BookingPool) {
  const query = boardQuery(pool);
  const board = useQuery(query);
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const api = holderDeskApi[pool];
  const refresh = () => queryClient.invalidateQueries({ queryKey: query.queryKey });
  const refuse = (error: Error) => {
    show(refusalMessage(error), 'err');
  };

  const book = useMutation({
    mutationFn: api.book,
    onSuccess: (booking) => {
      const borrowed = booking.loan === null ? '' : ` ${borrowedNote(booking.loan.lender_pool)}.`;
      show(`Booked ${slotSummary(booking)}. Check in within 15 minutes of the start.${borrowed}`, 'ok');
    },
    onError: refuse,
    onSettled: refresh,
  });
  const joinStandby = useMutation({
    mutationFn: api.joinStandby,
    onSuccess: () => {
      show(
        'You are on standby. A released slot is offered to you automatically; check in within 15 minutes when it is.',
        'info',
      );
    },
    onError: refuse,
    onSettled: refresh,
  });
  const act = useMutation({
    mutationFn: ({ id, action }: Act) => api.act(id, action),
    onSuccess: (booking, { action }) => {
      show(actedMessage(action, booking), 'ok');
    },
    onError: refuse,
    onSettled: refresh,
  });

  return { board, book, joinStandby, act };
}
