import { useState } from 'react';
import { Button, ButtonLink } from '../../ui/Button';
import { Kpi, KpiRow } from '../../ui/Kpi';
import { Panel } from '../../ui/Panel';
import { EmptyState } from '../../ui/states';
import { Segmented } from '../../ui/Segmented';
import type { AidaptivOffer, BookingAction, BookingBoard, BookingKind } from './api';
import { BookingList } from './BookingList';
import { borrowedNote, clockTime, duration, poolNames, shareName, sizesOf, slotSummary, span, stateLabels, weekday } from './format';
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
    <ul className="flex list-disc flex-col gap-1 pl-4 text-sm text-text">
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
        <li>{`When every GPU share is booked you can borrow an idle one from the ${poolNames[borrowFrom]}. ${borrowedNote(borrowFrom)}.`}</li>
      )}
    </ul>
  );
}

export function HolderDesk({ board, busy, showSlices, onBook, onJoinStandby, onAct }: HolderDeskProps) {
  const [chosen, setChosen] = useState<string | null>(null);
  const [picked, setPicked] = useState<BookingKind>('gpu');
  const kind: BookingKind = board.aidaptiv?.can_book === true ? picked : 'gpu';
  const bookable = board.slices.filter((slice) => slice.status !== 'not_bookable');
  const firstBookable = bookable.at(0);
  if (firstBookable === undefined) {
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
  const upcoming = board.bookings.find((booking) => booking.state === 'confirmed' || booking.state === 'active');
  const standby = board.bookings.find((booking) => booking.state === 'standby');
  if (noHours && board.bookings.length === 0) {
    return (
      <div className="flex flex-col gap-4">
        <EmptyState
          title="You need GPU hours before you can book"
          detail={
            board.pool === 'researcher'
              ? 'Ask the AI Lab administrators for GPU hours for your project. Once they give you hours, you can pick a time here.'
              : 'Your labs already run on shared GPU time. For project work outside class, ask for GPU hours first.'
          }
          action={
            <ButtonLink to="/gpu-hours" variant="primary">
              Ask for GPU time
            </ButtonLink>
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
    <div className="flex flex-col gap-4">
      <KpiRow>
        <Kpi
          label="GPU time left"
          value={duration(board.available_minutes)}
          detail={`${duration(board.slot_minutes)} per booking`}
        />
        <Kpi
          label="Next booking"
          value={upcoming === undefined ? 'None' : slotSummary(upcoming, sizes)}
          detail={upcoming === undefined ? 'Pick a time below' : stateLabels[upcoming.state]}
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
      {showSlices ? (
        <Panel title="GPU shares now">
          <SlicesNow slices={board.slices} />
        </Panel>
      ) : null}
      {board.aidaptiv === null ? null : <AidaptivChoice offer={board.aidaptiv} kind={kind} onChange={setPicked} />}
      <ol className="flex list-decimal flex-col gap-0.5 pl-5 text-sm text-text">
        <li>Pick a time in the table.</li>
        <li>Press Book this time.</li>
        <li>When it starts, press Check in (start your session).</li>
      </ol>
      <div className="grid gap-4 lg:grid-cols-[3fr_2fr]">
        {noHours ? (
          <EmptyState
            title="No GPU hours left"
            detail="You have used your GPU hours. Ask for more if your project needs them."
            action={<ButtonLink to="/gpu-hours">Ask for GPU time</ButtonLink>}
          />
        ) : (
          <Panel title={`Pick a ${duration(board.slot_minutes)} booking time`} flush>
            <div className="p-2">
              <SlotPicker
                days={board.days}
                sliceLabel={shareName(firstBookable.id, sizes)}
                borrowFrom={board.borrow_from}
                selected={selected?.starts_at ?? null}
                onSelect={setChosen}
              />
            </div>
            <div className="flex flex-wrap items-center justify-between gap-2 border-t border-line px-3.5 py-3">
              <div>
                <p className="text-sm text-muted">
                  {selected === null
                    ? 'No time selected'
                    : `Selected ${weekday(selected.starts_at)} ${span(selected.starts_at, selected.ends_at)}`}
                </p>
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
              <div className="flex gap-2">
                <Button disabled={busy || standby !== undefined} onClick={onJoinStandby}>
                  Join waiting list
                </Button>
                <Button
                  variant="primary"
                  disabled={busy || selected === null}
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
        <div className="flex flex-col gap-4">
          <Panel title="My bookings">
            <BookingList bookings={board.bookings} busy={busy} sizes={sizes} onAct={onAct} />
          </Panel>
          <Panel title="Booking rules">
            <BookingRules slotMinutes={board.slot_minutes} borrowFrom={board.borrow_from} />
          </Panel>
        </div>
      </div>
    </div>
  );
}
