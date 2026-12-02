import { useState } from 'react';
import { Button } from '../../ui/Button';
import { Kpi, KpiRow } from '../../ui/Kpi';
import { Panel } from '../../ui/Panel';
import { EmptyState } from '../../ui/states';
import type { BookingAction, BookingBoard } from './api';
import { BookingList } from './BookingList';
import { borrowedNote, clockTime, duration, poolNames, slotSummary, span, stateLabels, weekday } from './format';
import { SlicesNow } from './SlicesNow';
import { isBookable, SlotPicker } from './SlotPicker';

interface HolderDeskProps {
  board: BookingBoard;
  busy: boolean;
  showSlices: boolean;
  onBook: (startsAt: string) => void;
  onJoinStandby: () => void;
  onAct: (id: string, action: BookingAction) => void;
}

function BookingRules({ slotMinutes, borrowFrom }: { slotMinutes: number; borrowFrom: BookingBoard['borrow_from'] }) {
  return (
    <ul className="flex list-disc flex-col gap-1 pl-4 text-sm text-text">
      <li>{`One upcoming booking at a time, ${duration(slotMinutes)} each.`}</li>
      <li>Check in within 15 minutes of the start, or the slot goes to the next person on standby.</li>
      <li>
        A session that leaves the GPU idle for 20 minutes is stopped. You are charged only for the minutes your
        session held the GPU.
      </li>
      <li>The session stops when the slot ends.</li>
      {borrowFrom === null ? null : (
        <li>{`When every slice is booked you can borrow an idle one from the ${poolNames[borrowFrom]}. ${borrowedNote(borrowFrom)}.`}</li>
      )}
    </ul>
  );
}

export function HolderDesk({ board, busy, showSlices, onBook, onJoinStandby, onAct }: HolderDeskProps) {
  const [chosen, setChosen] = useState<string | null>(null);
  const bookable = board.slices.filter((slice) => slice.status !== 'not_bookable');
  const firstBookable = bookable.at(0);
  if (firstBookable === undefined) {
    return (
      <EmptyState
        title="No GPU slices are open for booking"
        detail="The AI Lab administrators have not opened any slices for booking yet. Check back later, or ask them when slices will be available."
      />
    );
  }
  const selected =
    board.days.flatMap((day) => day.slots).find((slot) => slot.starts_at === chosen && isBookable(slot)) ?? null;
  const upcoming = board.bookings.find((booking) => booking.state === 'confirmed' || booking.state === 'active');
  const standby = board.bookings.find((booking) => booking.state === 'standby');
  return (
    <div className="flex flex-col gap-4">
      <KpiRow>
        <Kpi
          label="GPU time left"
          value={duration(board.available_minutes)}
          detail={`${duration(board.slot_minutes)} per slot`}
        />
        <Kpi
          label="Next booking"
          value={upcoming === undefined ? 'None' : slotSummary(upcoming)}
          detail={upcoming === undefined ? 'Pick a slot below' : stateLabels[upcoming.state]}
        />
        <Kpi
          label="Standby"
          value={standby === undefined ? 'Off' : 'On'}
          detail={
            standby === undefined
              ? 'Join to be offered released slots'
              : `Waiting since ${clockTime(standby.created_at)}`
          }
        />
      </KpiRow>
      {showSlices ? (
        <Panel title="Slices now">
          <SlicesNow slices={board.slices} />
        </Panel>
      ) : null}
      <div className="grid gap-4 lg:grid-cols-[3fr_2fr]">
        <Panel title={`Pick a ${duration(board.slot_minutes)} slot`} flush>
          <div className="p-2">
            <SlotPicker
              days={board.days}
              sliceLabel={`${String(firstBookable.size_gb)} GB slice`}
              borrowFrom={board.borrow_from}
              selected={selected?.starts_at ?? null}
              onSelect={setChosen}
            />
          </div>
          <div className="flex flex-wrap items-center justify-between gap-2 border-t border-line px-3.5 py-3">
            <div>
              <p className="text-sm text-muted">
                {selected === null
                  ? 'No slot selected'
                  : `Selected ${weekday(selected.starts_at)} ${span(selected.starts_at, selected.ends_at)}`}
              </p>
              {selected?.status === 'full' && board.borrow_from !== null ? (
                <p className="text-sm text-warn">{borrowedNote(board.borrow_from)}</p>
              ) : null}
            </div>
            <div className="flex gap-2">
              <Button disabled={busy || standby !== undefined} onClick={onJoinStandby}>
                Join standby
              </Button>
              <Button
                variant="primary"
                disabled={busy || selected === null}
                onClick={() => {
                  if (selected !== null) {
                    onBook(selected.starts_at);
                  }
                }}
              >
                Book slot
              </Button>
            </div>
          </div>
        </Panel>
        <div className="flex flex-col gap-4">
          <Panel title="My bookings">
            <BookingList bookings={board.bookings} busy={busy} onAct={onAct} />
          </Panel>
          <Panel title="Booking rules">
            <BookingRules slotMinutes={board.slot_minutes} borrowFrom={board.borrow_from} />
          </Panel>
        </div>
      </div>
    </div>
  );
}
