import { Button } from '../../ui/Button';
import { ConfirmButton } from '../../ui/Dialog';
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

interface Question {
  title: string;
  detail: string;
  confirm: string;
  dismiss: string;
}

interface Choice {
  action: BookingAction;
  label: string;
  primary: boolean;
  off?: boolean;
  ask?: Question;
}

const askCancel: Question = {
  title: 'Cancel this booking?',
  detail: 'Someone else can then take the time. No GPU time is used.',
  confirm: 'Cancel the booking',
  dismiss: 'Keep the booking',
};

const askEnd: Question = {
  title: 'End this session?',
  detail: 'Programs running on the GPU stop now, and the rest of your booking is given up. Save your work first.',
  confirm: 'End it now',
  dismiss: 'Keep working',
};

const askLeave: Question = {
  title: 'Leave the waiting list?',
  detail: 'You lose your place. You can join again later.',
  confirm: 'Leave the list',
  dismiss: 'Stay on the list',
};

function checkInOpen(booking: Booking, now: string): boolean {
  return booking.starts_at !== null && Date.parse(booking.starts_at) <= Date.parse(now);
}

function choices(booking: Booking, now: string): readonly Choice[] {
  switch (booking.state) {
    case 'confirmed':
      return [
        { action: 'check-in', label: 'Check in', primary: checkInOpen(booking, now), off: !checkInOpen(booking, now) },
        { action: 'cancel', label: 'Cancel', primary: false, ask: askCancel },
      ];
    case 'active':
      return [
        { action: 'start-session', label: 'Start session', primary: false },
        { action: 'release', label: 'End session', primary: false, ask: askEnd },
      ];
    case 'standby':
      return [{ action: 'cancel', label: 'Leave waiting list', primary: false, ask: askLeave }];
    case 'completed':
    case 'released':
    case 'cancelled':
    case 'reclaimed':
      return [];
  }
}

function detail(booking: Booking, now: string): string {
  switch (booking.state) {
    case 'confirmed':
      return booking.starts_at === null || booking.check_in_closes_at === null
        ? ''
        : checkInOpen(booking, now)
          ? `Check-in is open. Press Check in by ${clockTime(booking.check_in_closes_at)}, or the time goes to someone else.`
          : `Check-in is open from ${clockTime(booking.starts_at)} to ${clockTime(booking.check_in_closes_at)}. Come back then and press Check in.`;
    case 'active':
      return booking.session_started_at === null
        ? 'Your session is starting on the GPU'
        : `Started at ${clockTime(booking.session_started_at)}${booking.ends_at === null ? '' : `. Stops at ${clockTime(booking.ends_at)}`}`;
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
  now: string;
  busy: boolean;
  sizes: ShareSizes;
  onAct: (id: string, action: BookingAction) => void;
}

export function BookingList({ bookings, now, busy, sizes, onAct }: BookingListProps) {
  return (
    <ul className="flex flex-col divide-y divide-line/70">
      {bookings.map((booking) => (
        <li key={booking.id} className="flex flex-wrap items-center justify-between gap-x-6 gap-y-3 py-4 first:pt-0 last:pb-0">
          <div className="flex min-w-0 flex-col gap-1">
            <p className="text-base font-medium text-ink">
              {booking.kind === 'aidaptiv' ? `aiDAPTIV session, ${slotSummary(booking, sizes)}` : slotSummary(booking, sizes)}
            </p>
            <p className="text-sm text-muted">{detail(booking, now)}</p>
            {booking.connect_command === null ? null : (
              <p className="text-sm text-text">
                Connect with <code className="font-mono">{booking.connect_command}</code>
              </p>
            )}
            {booking.session_note === null ? null : (
              <p role="status" className="text-sm text-warn">
                {booking.session_note}
              </p>
            )}
            {booking.loan === null ? null : (
              <p className="text-sm text-muted">{borrowedNote(booking.loan.lender_pool)}</p>
            )}
            {booking.loan === null || reclaimNotice(booking.loan) === null ? null : (
              <p role="alert" className="text-sm font-medium text-warn">
                {reclaimNotice(booking.loan)}
              </p>
            )}
          </div>
          <div className="flex flex-wrap items-center gap-2">
            <Pill tone={tones[booking.state]}>{stateLabels[booking.state]}</Pill>
            {choices(booking, now).map(({ ask, ...choice }) => ask !== undefined ? (
              <ConfirmButton
                key={choice.action}
                aria-label={`${choice.label}: ${slotSummary(booking, sizes)}`}
                disabled={busy}
                title={ask.title}
                detail={
                  <div className="flex flex-col gap-2">
                    <p className="font-medium text-ink">{slotSummary(booking, sizes)}</p>
                    <p>{ask.detail}</p>
                  </div>
                }
                confirm={ask.confirm}
                dismiss={ask.dismiss}
                danger
                onConfirm={() => {
                  onAct(booking.id, choice.action);
                }}
              >
                {choice.label}
              </ConfirmButton>
            ) : (
              <Button
                key={choice.action}
                variant={choice.primary ? 'primary' : 'secondary'}
                aria-label={`${choice.label}: ${slotSummary(booking, sizes)}`}
                disabled={busy || choice.off === true}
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
