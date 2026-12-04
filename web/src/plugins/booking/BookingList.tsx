import { Button } from '../../ui/Button';
import { Pill, type PillTone } from '../../ui/Pill';
import type { Booking, BookingAction, BookingState } from './api';
import { borrowedNote, clockTime, duration, reclaimNotice, slotSummary, stateLabels, type ShareSizes } from './format';

const tones: Record<BookingState, PillTone> = {
  standby: 'warn',
  confirmed: 'info',
  active: 'ok',
  completed: 'neutral',
  released: 'err',
  cancelled: 'neutral',
  reclaimed: 'warn',
};

interface Choice {
  action: BookingAction;
  label: string;
  primary: boolean;
}

function choices(state: BookingState): readonly Choice[] {
  switch (state) {
    case 'confirmed':
      return [
        { action: 'check-in', label: 'Check in', primary: true },
        { action: 'cancel', label: 'Cancel', primary: false },
      ];
    case 'active':
      return [
        { action: 'start-session', label: 'Start session', primary: false },
        { action: 'release', label: 'End session', primary: false },
      ];
    case 'standby':
      return [{ action: 'cancel', label: 'Leave waiting list', primary: false }];
    case 'completed':
    case 'released':
    case 'cancelled':
    case 'reclaimed':
      return [];
  }
}

function detail(booking: Booking): string {
  switch (booking.state) {
    case 'confirmed':
      return booking.starts_at === null || booking.check_in_closes_at === null
        ? ''
        : `Press Check in (start your session) from ${clockTime(booking.starts_at)} to ${clockTime(booking.check_in_closes_at)}.`;
    case 'active':
      return booking.session_started_at === null
        ? 'Your session is starting on the GPU'
        : `Session running since ${clockTime(booking.session_started_at)}`;
    case 'completed':
      return `${duration(booking.minutes_held ?? 0)} of GPU time used`;
    case 'reclaimed':
      return `${duration(booking.minutes_held ?? 0)} of GPU time used. The session ended because the GPU sat idle.`;
    case 'standby':
      return 'If someone cancels, their time is offered to you automatically';
    case 'released':
      return 'You did not check in within 15 minutes, so the time went to someone else';
    case 'cancelled':
      return 'Nothing used';
  }
}

interface BookingListProps {
  bookings: readonly Booking[];
  busy: boolean;
  sizes: ShareSizes;
  onAct: (id: string, action: BookingAction) => void;
}

export function BookingList({ bookings, busy, sizes, onAct }: BookingListProps) {
  if (bookings.length === 0) {
    return <p className="text-sm text-muted">No bookings yet. Pick a time on the left.</p>;
  }
  return (
    <ul className="flex flex-col divide-y divide-line">
      {bookings.map((booking) => (
        <li key={booking.id} className="flex flex-wrap items-center justify-between gap-2 py-2.5 first:pt-0 last:pb-0">
          <div>
            <p className="text-sm font-medium text-ink">
              {booking.kind === 'aidaptiv' ? `aiDAPTIV session, ${slotSummary(booking, sizes)}` : slotSummary(booking, sizes)}
            </p>
            <p className="text-xs text-muted">{detail(booking)}</p>
            {booking.connect_command === null ? null : (
              <p className="text-xs text-text">
                Connect with <code className="font-mono">{booking.connect_command}</code>
              </p>
            )}
            {booking.session_note === null ? null : (
              <p role="status" className="text-xs text-warn">
                {booking.session_note}
              </p>
            )}
            {booking.loan === null ? null : (
              <p className="text-xs text-muted">{borrowedNote(booking.loan.lender_pool)}</p>
            )}
            {booking.loan === null || reclaimNotice(booking.loan) === null ? null : (
              <p role="alert" className="text-xs font-semibold text-warn">
                {reclaimNotice(booking.loan)}
              </p>
            )}
          </div>
          <div className="flex items-center gap-2">
            <Pill tone={tones[booking.state]}>{stateLabels[booking.state]}</Pill>
            {choices(booking.state).map((choice) => (
              <Button
                key={choice.action}
                variant={choice.primary ? 'primary' : 'secondary'}
                aria-label={`${choice.label}: ${slotSummary(booking, sizes)}`}
                disabled={busy}
                onClick={() => {
                  onAct(booking.id, choice.action);
                }}
              >
                {choice.label}
              </Button>
            ))}
          </div>
        </li>
      ))}
    </ul>
  );
}
