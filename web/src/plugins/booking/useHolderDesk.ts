import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { StudioApiError } from '../../api/client';
import { useToasts } from '../../ui/toasts';
import {
  boardQuery,
  holderDeskApi,
  type Booking,
  type BookingAction,
  type BookingBoard,
  type BookingKind,
  type HolderPool,
} from './api';
import { borrowedNote, duration, shareName, sizesOf, slotSummary, type ShareSizes } from './format';

export function refusalMessage(error: Error): string {
  return error instanceof StudioApiError
    ? error.message
    : 'The studio could not be reached. Check your network connection, then try again.';
}

function actedMessage(action: BookingAction, booking: Booking, sizes: ShareSizes): string {
  const share = booking.slice_id === null ? 'your GPU share' : shareName(booking.slice_id, sizes);
  switch (action) {
    case 'check-in':
      if (booking.kind === 'aidaptiv') {
        return booking.session_started_at === null
          ? `Checked in. ${booking.session_note ?? 'Your aiDAPTIV session is starting; the studio retries every minute.'}`
          : 'Checked in. Your aiDAPTIV session is starting. The command to connect is under My bookings.';
      }
      return booking.session_started_at === null
        ? `Checked in to ${share}. ${booking.session_note ?? 'The cluster has not started your session yet; the studio retries every minute.'}`
        : `Checked in to ${share}. Your session is starting on the GPU.`;
    case 'release':
      return `Ended your session on ${share}. ${duration(booking.minutes_held ?? 0)} of GPU time was used.`;
    case 'start-session':
      return `Your session is starting on ${share}. If a fine-tuning run is using the GPU, it starts when the run ends.`;
    case 'cancel':
      return booking.slice_id === null
        ? 'You have left the waiting list.'
        : `Cancelled ${slotSummary(booking, sizes)}.`;
  }
}

interface Book {
  startsAt: string;
  kind: BookingKind;
}

interface Act {
  id: string;
  action: BookingAction;
}

export function useHolderDesk(pool: HolderPool) {
  const query = boardQuery(pool);
  const board = useQuery(query);
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const api = holderDeskApi[pool];
  const sizes = () => {
    const known = queryClient.getQueryData<BookingBoard>(query.queryKey);
    return known === undefined ? new Map<string, number>() : sizesOf(known);
  };
  const refresh = () => queryClient.invalidateQueries({ queryKey: query.queryKey });
  const refuse = (error: Error) => {
    show(refusalMessage(error), 'err');
  };

  const book = useMutation({
    mutationFn: ({ startsAt, kind }: Book) => api.book(startsAt, kind),
    onSuccess: (booking) => {
      const borrowed = booking.loan === null ? '' : ` ${borrowedNote(booking.loan.lender_pool)}.`;
      const what = booking.kind === 'aidaptiv' ? 'an aiDAPTIV session for ' : '';
      show(`Booked ${what}${slotSummary(booking, sizes())}. Press Check in (start your session) within 15 minutes of the start.${borrowed}`, 'ok');
    },
    onError: refuse,
    onSettled: refresh,
  });
  const joinStandby = useMutation({
    mutationFn: api.joinStandby,
    onSuccess: () => {
      show(
        'You are on the waiting list. If someone cancels, their time is offered to you automatically; press Check in within 15 minutes when it is.',
        'info',
      );
    },
    onError: refuse,
    onSettled: refresh,
  });
  const act = useMutation({
    mutationFn: ({ id, action }: Act) => api.act(id, action),
    onSuccess: (booking, { action }) => {
      show(actedMessage(action, booking, sizes()), 'ok');
    },
    onError: refuse,
    onSettled: refresh,
  });

  return { board, book, joinStandby, act };
}
