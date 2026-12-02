import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it } from 'vitest';
import type { ShellNav } from '../../api/client';
import { failApi, holdApi, serveApi } from '../../mocks/handlers';
import { r0StudentNav, studentNav } from '../../mocks/navigation';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import type { Booking, BookingBoard, BookingDay, BookingSlot } from './api';
import { slotSummary, span } from './format';

const boardPath = '/api/booking/student/board';
const utcHours = ['02', '04', '06', '08', '10', '12', '14'];

function day(date: string, statuses: readonly BookingSlot['status'][]): BookingDay {
  return {
    date,
    slots: statuses.map((status, index) => ({
      starts_at: `${date}T${utcHours[index] ?? '02'}:30:00Z`,
      ends_at: `${date}T${utcHours[index + 1] ?? '16'}:30:00Z`,
      status,
      free: status === 'free' ? 2 : 0,
      borrowable: false,
    })),
  };
}

const allFree: BookingSlot['status'][] = ['free', 'free', 'free', 'free', 'free', 'free', 'free'];

const studentBoard: BookingBoard = {
  read_at: '2026-12-03T03:40:00Z',
  pool: 'student',
  slot_minutes: 120,
  available_minutes: 600,
  borrow_from: null,
  days: [
    day('2026-12-03', ['past', 'in_progress', 'free', 'full', 'free', 'free', 'free']),
    day('2026-12-04', allFree),
    day('2026-12-05', allFree),
  ],
  slices: [
    { id: 'T0', size_gb: 96, purpose: 'Teaching model', status: 'not_bookable' },
    { id: 'S3', size_gb: 24, purpose: 'Student bookings', status: 'free' },
    { id: 'S4', size_gb: 24, purpose: 'Student bookings', status: 'booked' },
  ],
  bookings: [],
};

const confirmed: Booking = {
  id: '0195a3c2-0000-7000-8000-000000000001',
  pool: 'student',
  state: 'confirmed',
  slice_id: 'S3',
  starts_at: '2026-12-04T04:30:00Z',
  ends_at: '2026-12-04T06:30:00Z',
  check_in_closes_at: '2026-12-04T04:45:00Z',
  checked_in_at: null,
  session_started_at: null,
  ended_at: null,
  minutes_held: null,
  created_at: '2026-12-03T03:41:00Z',
  loan: null,
};

const researcherNav: ShellNav = {
  person: { display_name: 'Vikram Rao', roles: ['Researcher'] },
  sections: [
    { title: null, entries: [{ plugin: 'home', path: '/', label: 'Home' }] },
    { title: 'Compute', entries: [{ plugin: 'booking', path: '/research', label: 'Research home' }] },
  ],
};

function tomorrowAt(index: number) {
  const slot = studentBoard.days[1]?.slots[index];
  return slot === undefined ? '' : `Tomorrow ${span(slot.starts_at, slot.ends_at)}`;
}

describe('book gpu', () => {
  it('books_the_slot_the_student_picks', async () => {
    let requested: unknown;
    server.use(
      serveApi(boardPath, studentBoard),
      http.post('*/api/booking/student/bookings', async ({ request }) => {
        requested = await request.json();
        return HttpResponse.json(confirmed, { status: 201 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: studentNav, path: '/booking' });

    const slot = await screen.findByRole('button', { name: `${tomorrowAt(1)}: 2 free` });
    await user.click(slot);
    await user.click(screen.getByRole('button', { name: 'Book slot' }));

    expect(
      await screen.findByText(`Booked ${slotSummary(confirmed)}. Check in within 15 minutes of the start.`),
    ).toBeInTheDocument();
    expect(requested).toEqual({ starts_at: studentBoard.days[1]?.slots[1]?.starts_at });
    expect(slot).toHaveAttribute('aria-pressed', 'true');
  });

  it('lets_a_student_borrow_a_research_gpu_when_every_student_slice_is_booked', async () => {
    const borrowing: BookingBoard = {
      ...studentBoard,
      borrow_from: 'researcher',
      days: studentBoard.days.map((studentDay, index) =>
        index === 1
          ? {
              ...studentDay,
              slots: studentDay.slots.map((slot, slotIndex) =>
                slotIndex === 1 ? { ...slot, status: 'full', free: 0, borrowable: true } : slot,
              ),
            }
          : studentDay,
      ),
    };
    const borrowed: Booking = {
      ...confirmed,
      slice_id: 'R1',
      loan: { lender_pool: 'researcher', notice_at: null, stops_at: null },
    };
    let requested: unknown;
    server.use(
      serveApi(boardPath, borrowing),
      http.post('*/api/booking/student/bookings', async ({ request }) => {
        requested = await request.json();
        return HttpResponse.json(borrowed, { status: 201 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: studentNav, path: '/booking' });

    await user.click(await screen.findByRole('button', { name: `${tomorrowAt(1)}: Borrow a GPU` }));

    expect(
      screen.getByText("Borrowed from the research pool, may be reclaimed with 5 minutes' notice"),
    ).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Book slot' }));
    expect(
      await screen.findByText(/Check in within 15 minutes of the start\. Borrowed from the research pool/),
    ).toBeInTheDocument();
    expect(requested).toEqual({ starts_at: studentBoard.days[1]?.slots[1]?.starts_at });
  });

  it('tells_a_borrower_in_plain_words_when_the_gpu_is_wanted_back', async () => {
    const noticed: Booking = {
      ...confirmed,
      state: 'active',
      slice_id: 'R1',
      check_in_closes_at: null,
      session_started_at: '2026-12-04T04:33:00Z',
      loan: { lender_pool: 'researcher', notice_at: '2026-12-04T05:00:00Z', stops_at: '2026-12-04T05:05:00Z' },
    };
    server.use(serveApi(boardPath, { ...studentBoard, bookings: [noticed] }));
    renderStudio({ plugins, nav: studentNav, path: '/booking' });

    expect(
      await screen.findByText("Borrowed from the research pool, may be reclaimed with 5 minutes' notice"),
    ).toBeInTheDocument();
    expect(await screen.findByRole('alert')).toHaveTextContent(
      /The research pool needs this GPU back\. Your session stops at \d{2}:\d{2}\. Save your work before then\./,
    );
  });

  it('offers_only_free_slots', async () => {
    server.use(serveApi(boardPath, studentBoard));
    renderStudio({ plugins, nav: studentNav, path: '/booking' });

    const table = await screen.findByRole('table', { name: 'Slots you can book' });
    expect(within(table).getByRole('button', { name: /^Today .*: Past$/ })).toBeDisabled();
    expect(within(table).getByRole('button', { name: /^Today .*: In progress$/ })).toBeDisabled();
    expect(within(table).getByRole('button', { name: /^Today .*: Full$/ })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Book slot' })).toBeDisabled();
    expect(screen.getByText('10 h')).toBeInTheDocument();
  });

  it('explains_why_a_booking_was_refused', async () => {
    server.use(
      serveApi(boardPath, studentBoard),
      failApi(
        '/api/booking/student/bookings',
        409,
        'Every student slice is booked for that slot. Pick another slot, or join standby to be offered a released one.',
        'post',
      ),
    );
    const { user } = renderStudio({ plugins, nav: studentNav, path: '/booking' });

    await user.click(await screen.findByRole('button', { name: `${tomorrowAt(0)}: 2 free` }));
    await user.click(screen.getByRole('button', { name: 'Book slot' }));

    expect(
      await screen.findByText(
        'Every student slice is booked for that slot. Pick another slot, or join standby to be offered a released one.',
      ),
    ).toBeInTheDocument();
  });

  it('checks_in_to_a_confirmed_booking', async () => {
    let checkedIn = '';
    server.use(
      serveApi(boardPath, { ...studentBoard, bookings: [confirmed] }),
      http.post('*/api/booking/student/bookings/:id/:action', ({ params }) => {
        checkedIn = `${String(params.id)}/${String(params.action)}`;
        return HttpResponse.json({
          ...confirmed,
          state: 'active',
          check_in_closes_at: null,
          checked_in_at: '2026-12-04T04:33:00Z',
          session_started_at: '2026-12-04T04:33:00Z',
        });
      }),
    );
    const { user } = renderStudio({ plugins, nav: studentNav, path: '/booking' });

    await user.click(await screen.findByRole('button', { name: `Check in: ${slotSummary(confirmed)}` }));

    expect(await screen.findByText('Checked in to S3. Your session is starting on the GPU.')).toBeInTheDocument();
    expect(checkedIn).toBe(`${confirmed.id}/check-in`);
  });

  it('joins_standby_for_released_slots', async () => {
    server.use(
      serveApi(boardPath, studentBoard),
      http.post('*/api/booking/student/standby', () =>
        HttpResponse.json(
          { ...confirmed, state: 'standby', slice_id: null, starts_at: null, ends_at: null, check_in_closes_at: null },
          { status: 201 },
        ),
      ),
    );
    const { user } = renderStudio({ plugins, nav: studentNav, path: '/booking' });

    await user.click(await screen.findByRole('button', { name: 'Join standby' }));

    expect(
      await screen.findByText(
        'You are on standby. A released slot is offered to you automatically; check in within 15 minutes when it is.',
      ),
    ).toBeInTheDocument();
  });

  it('says_when_no_slices_are_open_for_booking', async () => {
    server.use(serveApi(boardPath, { ...studentBoard, slices: studentBoard.slices.slice(0, 1) }));
    renderStudio({ plugins, nav: studentNav, path: '/booking' });

    expect(await screen.findByRole('heading', { name: 'No GPU slices are open for booking' })).toBeInTheDocument();
  });

  it('shows_loading_while_the_slots_are_fetched', async () => {
    server.use(holdApi(boardPath));
    renderStudio({ plugins, nav: studentNav, path: '/booking' });

    expect(await screen.findByText('Loading the GPU slots')).toBeInTheDocument();
  });

  it('offers_retry_when_the_slots_cannot_be_loaded', async () => {
    server.use(failApi(boardPath, 503, 'The booking records could not be read or written. Try again in a minute.'));
    renderStudio({ plugins, nav: studentNav, path: '/booking' });

    expect(await screen.findByRole('alert')).toHaveTextContent('The booking records could not be read or written.');
  });

  it('denies_a_person_without_gpu_booking', async () => {
    renderStudio({ plugins, nav: r0StudentNav, path: '/booking' });

    expect(await screen.findByRole('heading', { name: 'You do not have access to this page' })).toBeInTheDocument();
  });
});

describe('research home', () => {
  it('shows_which_research_slices_are_free_now', async () => {
    server.use(
      serveApi('/api/booking/researcher/board', {
        ...studentBoard,
        pool: 'researcher',
        slot_minutes: 240,
        days: [day('2026-12-03', ['past', 'free', 'free'])],
        slices: [
          { id: 'R1', size_gb: 48, purpose: 'Researcher sessions', status: 'in_use' },
          { id: 'R2', size_gb: 48, purpose: 'Researcher sessions', status: 'free' },
        ],
      }),
    );
    renderStudio({ plugins, nav: researcherNav, path: '/research' });

    const slices = await screen.findByRole('list', { name: 'Slices now' });
    const items = within(slices).getAllByRole('listitem');
    expect(items[0]).toHaveTextContent('R1 · 48 GB');
    expect(items[0]).toHaveTextContent('In use');
    expect(items[1]).toHaveTextContent('Free');
    expect(screen.getByRole('heading', { name: 'Pick a 4 h slot' })).toBeInTheDocument();
  });
});
