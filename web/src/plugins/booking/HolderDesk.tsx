import { useState } from 'react';
import { Button } from '../../ui/Button';
import { Kpi, KpiRow } from '../../ui/Kpi';
import { Panel } from '../../ui/Panel';
import { EmptyState } from '../../ui/states';
import { Segmented } from '../../ui/Segmented';
import type { AidaptivOffer, BookingAction, BookingBoard, BookingKind } from './api';
import { BookingList } from './BookingList';
import { borrowedNote, clockTime, dayOf, duration, poolNames, sizesOf, span, stateLabels } from './format';
import { NextSteps } from './NextSteps';
import { SlicesNow } from './SlicesNow';
import { isBookable, SlotPicker } from './SlotPicker';

interface HolderDeskProps {
  board: BookingBoard;
  busy: boolean;
  showSlices: boolean;
  onBook: (startsAt: string, kind: BookingKind) => void;
  onJoinStandby: () => void;
  onAct: (id: string, action: BookingAction) => void;
}

const STANDBY_MINUTES = 30;

const kinds: readonly { value: BookingKind; label: string }[] = [
  { value: 'gpu', label: 'GPU session' },
  { value: 'aidaptiv', label: 'aiDAPTIV session' },
];

function aidaptivLine(offer: AidaptivOffer) {
  return offer.free === null || offer.total === null
    ? 'aiDAPTIV: free sessions not known right now'
    : `aiDAPTIV: ${String(offer.free)} of ${String(offer.total)} free`;
}

function AidaptivChoice({
  offer,
  kind,
  onChange,
}: {
  offer: AidaptivOffer;
  kind: BookingKind;
  onChange: (kind: BookingKind) => void;
}) {
  return (
    <div className="flex flex-wrap items-center gap-3">
      <p className="text-sm text-text">{aidaptivLine(offer)}</p>
      {offer.can_book ? <Segmented label="Booking type" options={kinds} value={kind} onChange={onChange} /> : null}
      {offer.note === null ? null : <p className="text-sm text-muted">{offer.note}</p>}
    </div>
  );
}

function BookingRules({ slotMinutes, borrowFrom }: { slotMinutes: number; borrowFrom: BookingBoard['borrow_from'] }) {
  return (
    <ul className="flex list-disc flex-col gap-2 pl-4 text-sm text-text">
      <li>{`One upcoming booking at a time, ${duration(slotMinutes)} each.`}</li>
      <li>
        Press Check in (start your session) within 15 minutes of the start, or your time goes to the next person on
        the waiting list.
      </li>
      <li>You can cancel a booking any time before it starts and nothing is used.</li>
      <li>
        A session that leaves the GPU idle for 20 minutes is stopped. You are charged only for the minutes your
        session held the GPU.
      </li>
      <li>The session stops when your booking time ends.</li>
      {borrowFrom === null ? null : (
        <li>{`When every GPU share is booked you can borrow an idle one from the ${poolNames[borrowFrom]}. It may be taken back with 5 minutes' notice.`}</li>
      )}
    </ul>
  );
}

export function HolderDesk({ board, busy, showSlices, onBook, onJoinStandby, onAct }: HolderDeskProps) {
  const [chosen, setChosen] = useState<string | null>(null);
  const [picked, setPicked] = useState<BookingKind>('gpu');
  const kind: BookingKind = board.aidaptiv?.can_book === true ? picked : 'gpu';
  const bookable = board.slices.filter((slice) => slice.status !== 'not_bookable');
  if (bookable.length === 0) {
    return (
      <EmptyState
        title="No GPU times are open yet"
        detail="The AI Lab administrators have not opened any GPU times for booking. Check back later, or ask the AI Lab administrators when they will open."
      />
    );
  }
  const selected =
    board.days.flatMap((day) => day.slots).find((slot) => slot.starts_at === chosen && isBookable(slot)) ?? null;
  const sizes = sizesOf(board);
  const noHours = board.available_minutes === 0;
  const tooLittle = board.available_minutes < board.slot_minutes;
  const upcoming = board.bookings.find((booking) => booking.state === 'confirmed' || booking.state === 'active');
  const confirmed = board.bookings.find((booking) => booking.state === 'confirmed');
  const standby = board.bookings.find((booking) => booking.state === 'standby');
  const taken = confirmed !== undefined || standby !== undefined;
  const running = board.bookings.some((booking) => booking.state === 'active' && booking.kind === 'gpu');
  if (noHours && board.bookings.length === 0) {
    return (
      <div className="flex flex-col gap-8">
        <EmptyState
          title="You need GPU hours before you can book"
          detail={
            board.pool === 'researcher'
              ? 'Ask the AI Lab administrators for GPU hours for your project. Once they give you hours, you can pick a time here.'
              : 'Your labs already run on shared GPU time. For project work outside class, ask the AI Lab administrators for GPU hours first.'
          }
        />
        {showSlices ? (
          <Panel title="GPU shares now">
            <SlicesNow slices={board.slices} />
          </Panel>
        ) : null}
      </div>
    );
  }
  return (
    <div className="flex flex-col gap-8">
      <KpiRow>
        <Kpi
          label="GPU time left"
          value={duration(board.available_minutes)}
          detail={`${duration(board.slot_minutes)} per booking`}
        />
        <Kpi
          label={upcoming?.state === 'active' ? 'Booking now' : 'Next booking'}
          value={
            upcoming === undefined || upcoming.starts_at === null || upcoming.ends_at === null
              ? 'None'
              : dayOf(upcoming.starts_at)
          }
          detail={
            upcoming === undefined || upcoming.starts_at === null || upcoming.ends_at === null
              ? 'Pick a time below'
              : `${span(upcoming.starts_at, upcoming.ends_at)}, ${stateLabels[upcoming.state].toLowerCase()}`
          }
        />
        <Kpi
          label="Waiting list"
          value={standby === undefined ? 'Off' : 'On'}
          detail={
            standby === undefined
              ? 'You get a booking if someone cancels'
              : `Waiting since ${clockTime(standby.created_at)}`
          }
        />
      </KpiRow>
      {board.bookings.length === 0 ? null : (
        <Panel title="My bookings">
          <BookingList bookings={board.bookings} now={board.read_at} busy={busy} sizes={sizes} onAct={onAct} />
        </Panel>
      )}
      {running ? <NextSteps /> : null}
      {board.aidaptiv === null || tooLittle ? null : <AidaptivChoice offer={board.aidaptiv} kind={kind} onChange={setPicked} />}
      {tooLittle ? (
        <EmptyState
          title="Not enough GPU time for another booking"
          detail={
            confirmed === undefined
              ? `A booking needs ${duration(board.slot_minutes)} and you have ${duration(board.available_minutes)} left. Ask the AI Lab administrators for more if your project needs it.`
              : `A booking needs ${duration(board.slot_minutes)} and you have ${duration(board.available_minutes)} left. Your next booking already holds its own time, and cancelling it gives that time back.`
          }
          action={
            board.available_minutes >= STANDBY_MINUTES && !taken ? (
              <Button disabled={busy} onClick={onJoinStandby}>
                Join waiting list
              </Button>
            ) : undefined
          }
        />
      ) : (
        <Panel
          title={`Pick a ${duration(board.slot_minutes)} booking time`}
          description="When it starts, you have 15 minutes to check in. After that the time goes to the next person."
        >
          <SlotPicker
            days={board.days}
            borrowFrom={board.borrow_from}
            selected={selected?.starts_at ?? null}
            onSelect={setChosen}
          />
          <div className="mt-5 flex flex-wrap items-center justify-between gap-x-6 gap-y-4">
            <div className="flex max-w-[60ch] flex-col gap-1">
              <p className="text-base font-medium text-ink">
                {selected === null
                  ? 'No time selected'
                  : `${dayOf(selected.starts_at)}, ${span(selected.starts_at, selected.ends_at)}`}
              </p>
              {taken ? (
                <p className="text-sm text-muted">
                  {confirmed === undefined
                    ? 'You are on the waiting list. Leave it under My bookings to book a time yourself.'
                    : 'You can have one upcoming booking at a time. Cancel it under My bookings to pick another time.'}
                </p>
              ) : null}
              {kind === 'aidaptiv' ? (
                <p className="text-sm text-muted">
                  An aiDAPTIV session uses your GPU time like any booking. Once you check in, the command to connect
                  appears under My bookings.
                </p>
              ) : null}
              {selected?.status === 'full' && board.borrow_from !== null && kind === 'gpu' ? (
                <p className="text-sm text-warn">{borrowedNote(board.borrow_from)}</p>
              ) : null}
            </div>
            <div className="flex flex-wrap gap-2">
              <Button disabled={busy || taken} onClick={onJoinStandby}>
                Join waiting list
              </Button>
              <Button
                variant={taken ? 'secondary' : 'primary'}
                disabled={busy || selected === null || taken}
                onClick={() => {
                  if (selected !== null) {
                    onBook(selected.starts_at, kind);
                  }
                }}
              >
                Book this time
              </Button>
            </div>
          </div>
        </Panel>
      )}
      <div className={`grid items-start gap-6 ${showSlices ? 'lg:grid-cols-2' : ''}`}>
        {showSlices ? (
          <Panel title="GPU shares now">
            <SlicesNow slices={board.slices} />
          </Panel>
        ) : null}
        <Panel title="Booking rules">
          <BookingRules slotMinutes={board.slot_minutes} borrowFrom={board.borrow_from} />
        </Panel>
      </div>
    </div>
  );
}
