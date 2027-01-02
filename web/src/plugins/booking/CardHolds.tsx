import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { StudioApiError } from '../../api/client';
import { ConfirmButton } from '../../ui/Dialog';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { useToasts } from '../../ui/toasts';
import { cardApi, cardHoldsQuery, type CardHold } from './api';
import { clockTime, dayOf, span } from './format';
import { refusalMessage } from './useHolderDesk';

export function holdSummary(hold: CardHold): string {
  return `${String(hold.size_gb)} GB on card ${hold.card}, ${dayOf(hold.starts_at)}, ${span(hold.starts_at, hold.ends_at)}`;
}

function detail(hold: CardHold, begun: boolean): string {
  if (hold.failure !== null) {
    return hold.failure;
  }
  return begun
    ? `Yours until ${clockTime(hold.ends_at)}. The session starts on its own once the card is ready.`
    : 'The session starts on its own at this time. You do not need to check in.';
}

function HoldRow({ hold, now, busy, onRelease }: { hold: CardHold; now: number; busy: boolean; onRelease: () => void }) {
  const begun = Date.parse(hold.starts_at) <= now;
  const failed = hold.failure !== null;
  return (
    <li className="flex flex-wrap items-center justify-between gap-x-6 gap-y-3 py-4 first:pt-0 last:pb-0">
      <div className="flex min-w-0 flex-col gap-1">
        <p className="text-base font-medium text-ink">{holdSummary(hold)}</p>
        <p className={`text-sm ${failed ? 'text-err' : 'text-muted'}`}>{detail(hold, begun)}</p>
      </div>
      <div className="flex flex-wrap items-center gap-2">
        <Pill tone={failed ? 'err' : begun ? 'ok' : 'info'}>{failed ? 'Failed' : begun ? 'In progress' : 'Booked'}</Pill>
        {failed ? null : (
          <ConfirmButton
            aria-label={`${begun ? 'End' : 'Cancel'}: ${holdSummary(hold)}`}
            disabled={busy}
            title={begun ? 'End this booking?' : 'Cancel this booking?'}
            detail={
              begun
                ? 'Programs running on the GPU stop now, and the rest of your booking is given up. Save your work first.'
                : 'Someone else can then take the time.'
            }
            confirm={begun ? 'End it now' : 'Cancel the booking'}
            dismiss="Keep the booking"
            danger
            onConfirm={onRelease}
          >
            {begun ? 'End' : 'Cancel'}
          </ConfirmButton>
        )}
      </div>
    </li>
  );
}

export function CardHolds() {
  const holds = useQuery(cardHoldsQuery);
  const client = useQueryClient();
  const show = useToasts((state) => state.show);
  const release = useMutation({
    mutationFn: (hold: CardHold) => cardApi.release(hold.id),
    onSuccess: (_, hold) => {
      show(`Given up ${holdSummary(hold)}.`, 'ok');
    },
    onError: (error) => {
      show(refusalMessage(error), 'err');
    },
    onSettled: () => client.invalidateQueries({ queryKey: ['booking'] }),
  });
  if (holds.data === undefined || holds.data.length === 0) {
    return holds.isError && !(holds.error instanceof StudioApiError && holds.error.status === 403) ? (
      <p role="alert" className="text-sm text-err">{`Your GPU card bookings could not be loaded. ${refusalMessage(holds.error)}`}</p>
    ) : null;
  }
  return (
    <Panel title="My GPU card bookings">
      <ul className="flex flex-col divide-y divide-line/70">
        {holds.data.map((hold) => (
          <HoldRow
            key={hold.id}
            hold={hold}
            now={holds.dataUpdatedAt}
            busy={release.isPending}
            onRelease={() => {
              release.mutate(hold);
            }}
          />
        ))}
      </ul>
    </Panel>
  );
}
