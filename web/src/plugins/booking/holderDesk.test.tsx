import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { beforeEach, describe, expect, it } from 'vitest';
import type { ShellNav } from '../../api/client';
import { failApi, holdApi, serveApi } from '../../mocks/handlers';
import { r0StudentNav } from '../../mocks/navigation';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import type { Booking, BookingBoard, BookingDay, BookingSlot } from './api';
import { sizesOf, slotSummary, span } from './format';

const boardPath = '/api/booking/researcher/board';
const refusedHours =
  'You have 1 h 30 min of GPU time left and this needs 2 h. Ask your faculty member or the AI Lab administrators for more hours.';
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
  bookings: [],  aidaptiv: null,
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
  loan: null,  kind: 'gpu',
  connect_command: null,
  session_note: null,
};

const sizes = sizesOf(studentBoard);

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

beforeEach(() => {
  server.use(serveApi('/api/booking/cards/holds', []), failApi('/api/booking/cards/menu', 403, 'You cannot book GPU cards.'));
});

describe('book gpu', () => {
  it('books_the_slot_the_student_picks', async () => {
    let requested: unknown;
    server.use(
      serveApi(boardPath, studentBoard),
      http.post('*/api/booking/researcher/bookings', async ({ request }) => {
        requested = await request.json();
        return HttpResponse.json(confirmed, { status: 201 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: researcherNav, path: '/research' });

    const slot = await screen.findByRole('button', { name: `${tomorrowAt(1)}: 2 free` });
    await user.click(slot);
    await user.click(screen.getByRole('button', { name: 'Book this time' }));

    expect(
      await screen.findByText(`Booked ${slotSummary(confirmed, sizes)}. Press Check in (start your session) within 15 minutes of the start.`),
    ).toBeInTheDocument();
    expect(requested).toEqual({ starts_at: studentBoard.days[1]?.slots[1]?.starts_at, kind: 'gpu' });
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
      http.post('*/api/booking/researcher/bookings', async ({ request }) => {
        requested = await request.json();
        return HttpResponse.json(borrowed, { status: 201 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: researcherNav, path: '/research' });

    await user.click(await screen.findByRole('button', { name: `${tomorrowAt(1)}: Borrow a GPU` }));

    expect(
      screen.getByText("Borrowed from the research pool, may be reclaimed with 5 minutes' notice"),
    ).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Book this time' }));
    expect(
      await screen.findByText(/within 15 minutes of the start\. Borrowed from the research pool/),
    ).toBeInTheDocument();
    expect(requested).toEqual({ starts_at: studentBoard.days[1]?.slots[1]?.starts_at, kind: 'gpu' });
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
    renderStudio({ plugins, nav: researcherNav, path: '/research' });

    expect(
      await screen.findByText("Borrowed from the research pool, may be reclaimed with 5 minutes' notice"),
    ).toBeInTheDocument();
    expect(await screen.findByRole('alert')).toHaveTextContent(
      /The research pool needs this GPU back\. Your session stops at \d{2}:\d{2}\. Save your work before then\./,
    );
  });

  it('says_a_session_waiting_for_a_gpu_share_is_not_charged', async () => {
    const waiting: Booking = {
      ...confirmed,
      state: 'active',
      check_in_closes_at: null,
      checked_in_at: '2026-12-04T04:30:00Z',
      session_note: 'Your session starts as soon as a GPU share is free. You are not charged until it is running.',
    };
    server.use(serveApi(boardPath, { ...studentBoard, bookings: [waiting] }));
    renderStudio({ plugins, nav: researcherNav, path: '/research' });

    expect(
      await screen.findByText(
        'Your session starts as soon as a GPU share is free. You are not charged until it is running.',
      ),
    ).toHaveAttribute('role', 'status');
  });

  it('offers_only_free_slots', async () => {
    server.use(serveApi(boardPath, studentBoard));
    renderStudio({ plugins, nav: researcherNav, path: '/research' });

    const table = await screen.findByRole('table', { name: 'Times you can book' });
    expect(within(table).getByRole('button', { name: /^Today .*: Past$/ })).toBeDisabled();
    expect(within(table).getByRole('button', { name: /^Today .*: In progress$/ })).toBeDisabled();
    expect(within(table).getByRole('button', { name: /^Today .*: Full$/ })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Book this time' })).toBeDisabled();
    expect(screen.getByText('10 h')).toBeInTheDocument();
  });

  it('explains_why_a_booking_was_refused', async () => {
    server.use(
      serveApi(boardPath, studentBoard),
      failApi(
        '/api/booking/researcher/bookings',
        409,
        'Every student GPU share is booked at that time. Pick another booking time, or join the waiting list to get a booking if someone cancels.',
        'post',
      ),
    );
    const { user } = renderStudio({ plugins, nav: researcherNav, path: '/research' });

    await user.click(await screen.findByRole('button', { name: `${tomorrowAt(0)}: 2 free` }));
    await user.click(screen.getByRole('button', { name: 'Book this time' }));

    expect(
      await screen.findByText(
        'Every student GPU share is booked at that time. Pick another booking time, or join the waiting list to get a booking if someone cancels.',
      ),
    ).toBeInTheDocument();
  });

  it('checks_in_to_a_confirmed_booking', async () => {
    let checkedIn = '';
    server.use(
      serveApi(boardPath, { ...studentBoard, read_at: '2026-12-04T04:33:00Z', bookings: [confirmed] }),
      http.post('*/api/booking/researcher/bookings/:id/:action', ({ params }) => {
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
    const { user } = renderStudio({ plugins, nav: researcherNav, path: '/research' });

    await user.click(await screen.findByRole('button', { name: `Check in: ${slotSummary(confirmed, sizes)}` }));

    expect(await screen.findByText('Checked in to GPU share S3 (24 GB). Your session is starting on the GPU.')).toBeInTheDocument();
    expect(checkedIn).toBe(`${confirmed.id}/check-in`);
  });

  it('starts_a_closed_session_again_while_the_booking_is_open', async () => {
    const active = {
      ...confirmed,
      state: 'active' as const,
      check_in_closes_at: null,
      checked_in_at: '2026-12-04T04:33:00Z',
      session_started_at: '2026-12-04T04:33:00Z',
    };
    let started = '';
    server.use(
      serveApi(boardPath, { ...studentBoard, bookings: [active] }),
      http.post('*/api/booking/researcher/bookings/:id/:action', ({ params }) => {
        started = `${String(params.id)}/${String(params.action)}`;
        return HttpResponse.json(active);
      }),
    );
    const { user } = renderStudio({ plugins, nav: researcherNav, path: '/research' });

    await user.click(await screen.findByRole('button', { name: `Start session: ${slotSummary(active, sizes)}` }));

    expect(
      await screen.findByText(
        'Your session is starting on GPU share S3 (24 GB). If a fine-tuning run is using the GPU, it starts when the run ends.',
      ),
    ).toBeInTheDocument();
    expect(started).toBe(`${confirmed.id}/start-session`);
  });

  it('joins_the_waiting_list_for_released_times', async () => {
    server.use(
      serveApi(boardPath, studentBoard),
      http.post('*/api/booking/researcher/standby', () =>
        HttpResponse.json(
          { ...confirmed, state: 'standby', slice_id: null, starts_at: null, ends_at: null, check_in_closes_at: null },
          { status: 201 },
        ),
      ),
    );
    const { user } = renderStudio({ plugins, nav: researcherNav, path: '/research' });

    await user.click(await screen.findByRole('button', { name: 'Join waiting list' }));

    expect(
      await screen.findByText(
        'You are on the waiting list. If someone cancels, their time is offered to you automatically; press Check in within 15 minutes when it is.',
      ),
    ).toBeInTheDocument();
  });

  it('names_the_gpu_share_and_how_to_check_in_for_a_booking', async () => {
    server.use(serveApi(boardPath, { ...studentBoard, bookings: [confirmed] }));
    renderStudio({ plugins, nav: researcherNav, path: '/research' });

    const item = (await screen.findByRole('heading', { name: 'My bookings' })).closest('section');
    expect(item).toHaveTextContent('GPU share S3 (24 GB)');
    expect(item).toHaveTextContent('Check-in is open from 10:00 to 10:15.');
  });

  it('keeps_check_in_and_a_second_booking_off_until_they_can_work', async () => {
    server.use(serveApi(boardPath, { ...studentBoard, bookings: [confirmed] }));
    const { user } = renderStudio({ plugins, nav: researcherNav, path: '/research' });

    expect(await screen.findByRole('button', { name: `Check in: ${slotSummary(confirmed, sizes)}` })).toBeDisabled();
    await user.click(screen.getByRole('button', { name: `${tomorrowAt(2)}: 2 free` }));
    expect(screen.getByRole('button', { name: 'Book this time' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Join waiting list' })).toBeDisabled();
    expect(screen.getByText(/You can have one upcoming booking at a time/)).toBeInTheDocument();
  });

  it('says_the_next_booking_holds_the_time_when_little_is_left', async () => {
    server.use(serveApi(boardPath, { ...studentBoard, available_minutes: 0, bookings: [confirmed] }));
    renderStudio({ plugins, nav: researcherNav, path: '/research' });

    expect(await screen.findByRole('heading', { name: 'Not enough GPU time for another booking' })).toBeInTheDocument();
    expect(screen.getByText(/Your next booking already holds its own time/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Book this time' })).toBeNull();
  });

  it('offers_the_waiting_list_when_less_than_one_booking_is_left', async () => {
    server.use(serveApi(boardPath, { ...studentBoard, available_minutes: 45 }));
    renderStudio({ plugins, nav: researcherNav, path: '/research' });

    expect(await screen.findByText(/A booking needs 2 h and you have 45 min left/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Join waiting list' })).toBeEnabled();
  });

  it('says_what_to_do_with_a_running_session', async () => {
    const nav: ShellNav = {
      ...researcherNav,
      sections: [
        ...researcherNav.sections,
        { title: 'More', entries: [{ plugin: 'finetune', path: '/finetune', label: 'Fine-tune' }] },
      ],
    };
    const active: Booking = { ...confirmed, state: 'active', session_started_at: '2026-12-04T04:33:00Z' };
    server.use(serveApi(boardPath, { ...studentBoard, bookings: [active] }));
    renderStudio({ plugins, nav, path: '/research' });

    expect(await screen.findByText('Started at 10:03. Stops at 12:00')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Fine-tune a model' })).toHaveAttribute('href', '/finetune');
    expect(screen.queryByRole('link', { name: 'Run one of my models' })).toBeNull();
  });

  it('cancels_a_booking_and_says_so_in_plain_words', async () => {
    server.use(
      serveApi(boardPath, { ...studentBoard, bookings: [confirmed] }),
      http.post('*/api/booking/researcher/bookings/:id/cancel', () =>
        HttpResponse.json({ ...confirmed, state: 'cancelled' }),
      ),
    );
    const { user } = renderStudio({ plugins, nav: researcherNav, path: '/research' });

    await user.click(await screen.findByRole('button', { name: `Cancel: ${slotSummary(confirmed, sizes)}` }));
    await user.click(within(await screen.findByRole('dialog', { name: 'Cancel this booking?' })).getByRole('button', { name: 'Cancel the booking' }));

    expect(await screen.findByText(`Cancelled ${slotSummary(confirmed, sizes)}.`)).toBeInTheDocument();
  });

  it('tells_a_person_with_no_gpu_hours_who_to_ask', async () => {
    server.use(serveApi(boardPath, { ...studentBoard, available_minutes: 0 }));
    renderStudio({ plugins, nav: researcherNav, path: '/research' });

    expect(await screen.findByRole('heading', { name: 'You need GPU hours before you can book' })).toBeInTheDocument();
    expect(screen.getByText(/ask the AI Lab administrators for GPU hours first/)).toBeInTheDocument();
    expect(screen.queryByRole('link', { name: 'Ask for GPU time' })).toBeNull();
    expect(screen.queryByRole('button', { name: 'Book this time' })).toBeNull();
    expect(screen.queryByRole('heading', { name: 'My bookings' })).toBeNull();
    expect(screen.queryByText(/0 min/)).toBeNull();
  });

  it('never_sends_a_person_to_a_request_hours_form_that_does_not_exist', async () => {
    server.use(serveApi(boardPath, studentBoard), failApi('/api/booking/researcher/bookings', 409, refusedHours, 'post'));
    const { user } = renderStudio({ plugins, nav: researcherNav, path: '/research' });

    await user.click(await screen.findByRole('button', { name: `${tomorrowAt(0)}: 2 free` }));
    await user.click(screen.getByRole('button', { name: 'Book this time' }));

    expect(
      await screen.findByText(
        refusedHours,
      ),
    ).toBeInTheDocument();
  });

  it('says_when_no_slices_are_open_for_booking', async () => {
    server.use(serveApi(boardPath, { ...studentBoard, slices: studentBoard.slices.slice(0, 1) }));
    renderStudio({ plugins, nav: researcherNav, path: '/research' });

    expect(await screen.findByRole('heading', { name: 'No GPU times are open yet' })).toBeInTheDocument();
  });

  it('shows_loading_while_the_slots_are_fetched', async () => {
    server.use(holdApi(boardPath));
    renderStudio({ plugins, nav: researcherNav, path: '/research' });

    expect(await screen.findByText('Loading the GPU times')).toBeInTheDocument();
  });

  it('offers_retry_when_the_slots_cannot_be_loaded', async () => {
    server.use(failApi(boardPath, 503, 'The booking records could not be read or written. Try again in a minute.'));
    renderStudio({ plugins, nav: researcherNav, path: '/research' });

    expect(await screen.findByRole('alert')).toHaveTextContent('The booking records could not be read or written.');
  });

  it('denies_a_person_without_gpu_booking', async () => {
    renderStudio({ plugins, nav: r0StudentNav, path: '/research' });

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

    const slices = await screen.findByRole('list', { name: 'GPU shares now' });
    const items = within(slices).getAllByRole('listitem');
    expect(items[0]).toHaveTextContent('(48 GB)');
    expect(items[0]).toHaveTextContent('In use');
    expect(items[1]).toHaveTextContent('Free');
    expect(screen.getByRole('heading', { name: 'Pick a 4 h booking time' })).toBeInTheDocument();
  });
});

describe('aidaptiv sessions', () => {
  const researcherBoard: BookingBoard = {
    ...studentBoard,
    pool: 'researcher',
    aidaptiv: { free: 3, total: 4, can_book: true, note: null },
  };

  it('shows_how_many_are_free_and_books_one_when_chosen', async () => {
    let requested: unknown;
    server.use(
      serveApi(boardPath, researcherBoard),
      http.post('*/api/booking/researcher/bookings', async ({ request }) => {
        requested = await request.json();
        return HttpResponse.json({ ...confirmed, pool: 'researcher', kind: 'aidaptiv' }, { status: 201 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: researcherNav, path: '/research' });

    expect(await screen.findByText('aiDAPTIV: 3 of 4 free')).toBeInTheDocument();
    await user.click(screen.getByRole('radio', { name: 'aiDAPTIV session' }));
    await user.click(screen.getByRole('button', { name: `${tomorrowAt(1)}: 2 free` }));
    await user.click(screen.getByRole('button', { name: 'Book this time' }));

    expect(await screen.findByText(/^Booked an aiDAPTIV session for /)).toBeInTheDocument();
    expect(requested).toEqual({ starts_at: studentBoard.days[1]?.slots[1]?.starts_at, kind: 'aidaptiv' });
  });

  it('says_why_it_cannot_be_chosen', async () => {
    server.use(
      serveApi(boardPath, {
        ...researcherBoard,
        aidaptiv: {
          free: 3,
          total: 4,
          can_book: false,
          note: 'aiDAPTIV sessions need cluster access. Ask the AI Lab administrators to give you cluster access.',
        },
      }),
    );
    renderStudio({ plugins, nav: researcherNav, path: '/research' });

    expect(await screen.findByText('aiDAPTIV: 3 of 4 free')).toBeInTheDocument();
    expect(screen.getByText(/need cluster access/)).toBeInTheDocument();
    expect(screen.queryByRole('radio', { name: 'aiDAPTIV session' })).not.toBeInTheDocument();
  });

  it('is_never_mentioned_when_not_offered', async () => {
    server.use(serveApi(boardPath, studentBoard));
    renderStudio({ plugins, nav: researcherNav, path: '/research' });

    expect(await screen.findByRole('button', { name: 'Book this time' })).toBeInTheDocument();
    expect(screen.queryByText(/aiDAPTIV/)).not.toBeInTheDocument();
  });

  it('shows_the_command_to_connect_once_the_session_runs', async () => {
    const running: Booking = {
      ...confirmed,
      pool: 'researcher',
      state: 'active',
      check_in_closes_at: null,
      checked_in_at: '2026-12-04T04:32:00Z',
      session_started_at: '2026-12-04T04:33:00Z',
      kind: 'aidaptiv',
      connect_command: 'ssh -p 32222 priya@10.37.0.16',
    };
    const waiting: Booking = {
      ...running,
      id: '0195a3c2-0000-7000-8000-000000000002',
      session_started_at: null,
      connect_command: null,
      session_note: 'All 4 aiDAPTIV sessions are in use. Yours starts as soon as one ends, while your booking lasts.',
    };
    server.use(serveApi(boardPath, { ...researcherBoard, bookings: [running, waiting] }));
    renderStudio({ plugins, nav: researcherNav, path: '/research' });

    expect(await screen.findByText('ssh -p 32222 priya@10.37.0.16')).toBeInTheDocument();
    expect(
      screen.getByText('All 4 aiDAPTIV sessions are in use. Yours starts as soon as one ends, while your booking lasts.'),
    ).toHaveAttribute('role', 'status');
    expect(screen.getAllByText(/^aiDAPTIV session, /)).toHaveLength(2);
  });
});
