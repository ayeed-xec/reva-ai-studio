import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ShellNav } from '../../api/client';
import { serveApi } from '../../mocks/handlers';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import type {
  Attendance,
  BlockRequest,
  LiveClass,
  LabRequest,
  PersonalRequest,
  PlanPreview,
  Reservation,
} from './api';

const home = {
  title: null,
  entries: [{ plugin: 'home', path: '/', label: 'Home' }],
};

function navFor(role: string, path: string, label: string): ShellNav {
  return {
    person: { display_name: 'Generated tester', roles: [role] },
    sections: [
      home,
      { title: 'Planner', entries: [{ plugin: 'planner', path, label }] },
    ],
  };
}

const cohortId = '11111111-1111-4111-8111-111111111111';
const labId = '22222222-2222-4222-8222-222222222222';

const reservation: Reservation = {
  id: '33333333-3333-4333-8333-333333333333',
  kind: 'lab',
  state: 'confirmed',
  title: 'Image classification',
  cohortId,
  assignmentId: null,
  userId: null,
  startsAt: '2027-01-04T09:00:00Z',
  endsAt: '2027-01-04T12:00:00Z',
  students: 100,
  gpuMinutesNeeded: 3600,
  gpuMinutesOffered: 5760,
  slotsPerStudent: 1,
  seriesId: null,
  reason: '',
};

const preview: PlanPreview = {
  reservations: [{ ...reservation, state: 'requested' }],
  groups: 4,
  turnMinutes: 45,
  gpuMinutesPerStudent: 40,
  seats: 32,
  decision: { outcome: 'approved' },
  warnings: [],
};

describe('timetable and booking', () => {
  it('previews_groups_and_turns_then_confirms_the_booking', async () => {
    const previews: LabRequest[] = [];
    const bookings: LabRequest[] = [];
    server.use(
      serveApi('/api/people/teaching/cohorts', {
        cohorts: [
          {
            id: cohortId,
            name: 'CSE 3A',
            programme: null,
            year_of_study: 3,
            enrolled: 100,
            faculty: [],
          },
        ],
      }),
      serveApi('/api/labs/labs', {
        labs: [
          {
            id: labId,
            slug: 'L1',
            title: 'Image classification',
            latest_version: 2,
            latest_published: true,
            assignments: 0,
            team: [],
            batches: [],
          },
        ],
      }),
      http.post('*/api/planner/preview', async ({ request }) => {
        previews.push((await request.json()) as LabRequest);
        return HttpResponse.json(preview);
      }),
      http.post('*/api/planner/labs', async ({ request }) => {
        bookings.push((await request.json()) as LabRequest);
        return HttpResponse.json({ ...preview, reservations: [reservation] });
      }),
    );
    const { user } = renderStudio({
      plugins,
      nav: navFor('Faculty', '/planner/booking', 'Timetable and booking'),
      path: '/planner/booking',
    });

    await screen.findByRole('option', { name: 'CSE 3A' });
    await user.selectOptions(
      screen.getByRole('combobox', { name: 'Batch' }),
      cohortId,
    );
    await screen.findByRole('option', { name: 'Image classification' });
    await user.selectOptions(
      screen.getByRole('combobox', { name: 'Lab' }),
      labId,
    );
    await user.type(screen.getByLabelText('Starts at'), '2027-01-04T09:00');
    await user.clear(screen.getByLabelText('Repeat weeks'));
    await user.type(screen.getByLabelText('Repeat weeks'), '12');
    await user.click(screen.getByRole('button', { name: 'Preview' }));

    expect(
      await screen.findByText('Approved automatically'),
    ).toBeInTheDocument();
    expect(screen.getByText('45 minutes')).toBeInTheDocument();
    expect(previews[0]).toMatchObject({
      cohortId,
      labId,
      labVersion: 2,
      minutes: 120,
      repeatWeeks: 12,
    });

    await user.click(screen.getByRole('button', { name: 'Confirm booking' }));
    expect(await screen.findByText('Booked')).toBeInTheDocument();
    expect(bookings).toHaveLength(1);
    expect(screen.getByText(/Confirmed/)).toBeInTheDocument();
    await user.type(screen.getByLabelText('Minutes'), '0');
    expect(screen.queryByText('Booked')).not.toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Confirm booking' })).not.toBeInTheDocument();
  });

  it('shows_alternatives_when_the_time_does_not_fit', async () => {
    const previews: LabRequest[] = [];
    server.use(
      serveApi('/api/people/teaching/cohorts', {
        cohorts: [
          {
            id: cohortId,
            name: 'CSE 3A',
            programme: null,
            year_of_study: 3,
            enrolled: 100,
            faculty: [],
          },
        ],
      }),
      serveApi('/api/labs/labs', {
        labs: [
          {
            id: labId,
            slug: 'L1',
            title: 'Image classification',
            latest_version: 1,
            latest_published: true,
            assignments: 0,
            team: [],
            batches: [],
          },
        ],
      }),
      http.post('*/api/planner/preview', async ({ request }) => {
        previews.push((await request.json()) as LabRequest);
        return HttpResponse.json({
          ...preview,
          decision: {
            outcome: 'alternatives',
            options: [
              { kind: 'longer_lab', minutes: 240 },
              { kind: 'ask_admin' },
            ],
          },
        });
      }),
    );
    const { user } = renderStudio({
      plugins,
      nav: navFor('Faculty', '/planner/booking', 'Timetable and booking'),
      path: '/planner/booking',
    });

    await screen.findByRole('option', { name: 'CSE 3A' });
    await user.selectOptions(
      screen.getByRole('combobox', { name: 'Batch' }),
      cohortId,
    );
    await screen.findByRole('option', { name: 'Image classification' });
    await user.selectOptions(
      screen.getByRole('combobox', { name: 'Lab' }),
      labId,
    );
    await user.type(screen.getByLabelText('Starts at'), '2027-01-04T09:00');
    await user.click(screen.getByRole('button', { name: 'Preview' }));

    const options = await screen.findByRole('list', { name: 'Alternatives' });
    expect(
      within(options).getByText('A longer lab of 240 minutes'),
    ).toBeInTheDocument();
    expect(
      within(options).getByText('Ask an administrator'),
    ).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Send for approval' })).toBeInTheDocument();
    await user.click(within(options).getByRole('button', { name: 'A longer lab of 240 minutes' }));
    expect(screen.getByLabelText('Minutes')).toHaveValue(240);
    await vi.waitFor(() => {
      expect(previews.map((body) => body.minutes)).toEqual([120, 240]);
    });
  });
});

describe('semester booking', () => {
  const batch = { id: cohortId, name: 'CSE 3A', programme: null, year_of_study: 3, enrolled: 60, faculty: [] };
  const labs = ['Image classification', 'Text search'].map((title, index) => ({
    id: `22222222-2222-4222-8222-22222222222${String(index)}`,
    slug: `L${String(index)}`,
    title,
    latest_version: 1,
    latest_published: true,
    assignments: 0,
    team: [],
    batches: [],
  }));

  function openSemester(onBook: (body: LabRequest) => Response) {
    server.use(
      serveApi('/api/people/teaching/cohorts', { cohorts: [batch] }),
      serveApi('/api/labs/labs', { labs }),
      serveApi('/api/planner/calendar', []),
      http.post('*/api/planner/preview', () => HttpResponse.json(preview)),
      http.post('*/api/planner/labs', async ({ request }) => onBook((await request.json()) as LabRequest)),
    );
    return renderStudio({
      plugins,
      nav: navFor('Faculty', '/planner/booking', 'Timetable and booking'),
      path: '/planner/booking',
    });
  }

  it('lets_an_administrator_who_teaches_no_batch_choose_any_batch', async () => {
    server.use(
      http.get('*/api/people/teaching/cohorts', () =>
        HttpResponse.json({ error: { code: 'forbidden', message: 'No' } }, { status: 403 }),
      ),
      serveApi('/api/people/cohorts', { cohorts: [batch] }),
      serveApi('/api/labs/labs', { labs }),
      serveApi('/api/planner/calendar', []),
    );
    renderStudio({
      plugins,
      nav: navFor('Admin', '/planner/booking', 'Timetable and booking'),
      path: '/planner/booking',
    });

    expect(await screen.findByRole('option', { name: 'CSE 3A' })).toBeInTheDocument();
    expect(screen.queryByText(/could not be loaded/)).not.toBeInTheDocument();
  });

  it('books_a_different_lab_each_week_and_skips_a_holiday', async () => {
    const booked: LabRequest[] = [];
    const { user } = openSemester((body) => {
      booked.push(body);
      return HttpResponse.json({ ...preview, reservations: [reservation] });
    });
    await user.click(await screen.findByRole('radio', { name: 'Semester' }));
    await user.type(screen.getByLabelText('First class'), '2027-02-01T09:00');
    await screen.findByRole('option', { name: 'Image classification' });
    await user.selectOptions(screen.getByLabelText('Lab for week 1'), 'Image classification');
    await user.selectOptions(screen.getByLabelText('Add week 2'), 'No lab this week');
    await user.selectOptions(screen.getByLabelText('Add week 3'), 'Text search');
    expect(screen.queryByRole('button', { name: /^Book / })).not.toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Check the weeks' }));
    await user.click(await screen.findByRole('button', { name: 'Book 2 labs' }));

    expect(await screen.findByText('Semester booked')).toBeInTheDocument();
    expect(booked.map(({ labId: lab, startsAt, minutes, repeatWeeks }) => [lab, startsAt, minutes, repeatWeeks])).toEqual([
      [labs[0]?.id, '2027-02-01T03:30:00.000Z', 120, 0],
      [labs[1]?.id, '2027-02-15T03:30:00.000Z', 120, 0],
    ]);
  });

  it('keeps_the_booked_weeks_when_one_fails_and_books_only_the_rest', async () => {
    const tried: string[] = [];
    const { user } = openSemester((body) => {
      tried.push(body.startsAt);
      return tried.length === 2
        ? HttpResponse.json({ code: 'conflict', message: 'The GPU is blocked then.' }, { status: 409 })
        : HttpResponse.json({ ...preview, reservations: [reservation] });
    });
    await user.click(await screen.findByRole('radio', { name: 'Semester' }));
    await user.type(screen.getByLabelText('First class'), '2027-02-01T09:00');
    await screen.findByRole('option', { name: 'Image classification' });
    await user.selectOptions(screen.getByLabelText('Lab for week 1'), 'Image classification');
    await user.selectOptions(screen.getByLabelText('Add week 2'), 'Text search');
    await user.click(screen.getByRole('button', { name: 'Check the weeks' }));
    await user.click(await screen.findByRole('button', { name: 'Book 2 labs' }));

    expect(await screen.findByRole('alert')).toHaveTextContent('The GPU is blocked then. Weeks marked Booked are saved.');
    await user.click(screen.getByRole('button', { name: 'Book 1 lab' }));
    expect(await screen.findByText('Semester booked')).toBeInTheDocument();
    expect(tried).toEqual(['2027-02-01T03:30:00.000Z', '2027-02-08T03:30:00.000Z', '2027-02-08T03:30:00.000Z']);
  });

  it('refuses_a_first_class_in_the_past', async () => {
    const { user } = openSemester(() => HttpResponse.json(preview));
    await user.click(await screen.findByRole('radio', { name: 'Semester' }));
    await user.type(screen.getByLabelText('First class'), '2020-02-01T09:00');
    await screen.findByRole('option', { name: 'Image classification' });
    await user.selectOptions(screen.getByLabelText('Lab for week 1'), 'Image classification');
    await user.click(screen.getByRole('button', { name: 'Check the weeks' }));
    expect(await screen.findByRole('alert')).toHaveTextContent('That time has passed.');
  });
});

describe('booked labs', () => {
  it('lists_only_my_batches_and_cancels_a_whole_series_with_a_reason', async () => {
    const cancelled: [string, unknown][] = [];
    const weekly = [1, 2].map((week) => ({
      ...reservation,
      id: `9999999${String(week)}-3333-4333-8333-333333333333`,
      startsAt: `2099-01-0${String(week)}T09:00:00Z`,
      endsAt: `2099-01-0${String(week)}T11:00:00Z`,
      seriesId: '99999999-3333-4333-8333-333333333333',
    }));
    server.use(
      serveApi('/api/people/teaching/cohorts', {
        cohorts: [{ id: cohortId, name: 'CSE 3A', programme: null, year_of_study: 3, enrolled: 60, faculty: [] }],
      }),
      serveApi('/api/planner/calendar', [...weekly, { ...reservation, title: 'Another batch', cohortId: labId }]),
      http.post('*/api/planner/reservations/:id/cancel', async ({ params, request }) => {
        cancelled.push([String(params.id), await request.json()]);
        return HttpResponse.json({ ...reservation, state: 'cancelled' });
      }),
    );
    const { user } = renderStudio({
      plugins,
      nav: navFor('Faculty', '/planner/booking', 'Timetable and booking'),
      path: '/planner/booking',
    });
    const list = await screen.findByRole('list', { name: 'Booked labs' });
    expect(within(list).getAllByRole('listitem')).toHaveLength(2);
    expect(within(list).queryByText('Another batch')).not.toBeInTheDocument();

    await user.click(within(list).getAllByRole('button', { name: /^Cancel / })[0] ?? list);
    const dialog = await screen.findByRole('dialog', { name: 'Cancel Image classification?' });
    await user.click(within(dialog).getByRole('button', { name: 'Cancel booking' }));
    expect(await within(dialog).findByText('Write a short reason first.')).toBeInTheDocument();
    await user.type(within(dialog).getByLabelText('Reason'), 'Exam week');
    await user.click(within(dialog).getByRole('checkbox', { name: 'Cancel all 2 weeks of this lab still to come' }));
    await user.click(within(dialog).getByRole('button', { name: 'Cancel all weeks' }));

    expect(await screen.findByText('2 bookings are cancelled.')).toBeInTheDocument();
    expect(cancelled).toEqual(weekly.map(({ id }) => [id, { reason: 'Exam week' }]));
  });
});

describe('gpu calendar', () => {
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ['Date'], now: new Date('2027-01-05T06:00:00Z') });
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it('lists_the_week_blocks_time_and_approves_a_request', async () => {
    const blocks: BlockRequest[] = [];
    const decisions: unknown[] = [];
    const waiting: Reservation = {
      ...reservation,
      id: '44444444-4444-4444-8444-444444444444',
      kind: 'practice',
      state: 'requested',
      title: 'Practice',
    };
    server.use(
      serveApi('/api/planner/calendar', [reservation, waiting]),
      http.post('*/api/planner/blocks', async ({ request }) => {
        blocks.push((await request.json()) as BlockRequest);
        return HttpResponse.json({ ...reservation, kind: 'block' });
      }),
      http.post(
        '*/api/planner/reservations/:id/decide',
        async ({ request }) => {
          decisions.push(await request.json());
          return HttpResponse.json({ ...waiting, state: 'confirmed' });
        },
      ),
    );
    const { user } = renderStudio({
      plugins,
      nav: navFor('Admin', '/planner/calendar', 'GPU calendar'),
      path: '/planner/calendar',
    });

    const monday = await screen.findByRole('region', { name: 'Mon 4 Jan' });
    expect(screen.getByRole('heading', { name: '4 Jan to 10 Jan 2027' })).toBeInTheDocument();
    expect(within(monday).getByText('Image classification')).toBeInTheDocument();
    expect(within(monday).getAllByText('14:30 to 17:30')).toHaveLength(2);
    await user.click(screen.getByRole('button', { name: 'Approve Practice' }));
    expect(decisions).toEqual([
      { approve: true, reason: '', overrideBlocks: false },
    ]);

    await user.click(screen.getByRole('button', { name: 'Block time' }));
    await user.type(screen.getByLabelText('Block from'), '2027-01-26T00:00');
    await user.type(screen.getByLabelText('Block until'), '2027-01-27T00:00');
    await user.type(screen.getByLabelText('Reason'), 'Republic Day');
    await user.click(screen.getByRole('button', { name: 'Block this time' }));
    await vi.waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    });
    expect(screen.getByText('Image classification')).toBeInTheDocument();
    expect(blocks).toHaveLength(1);
    expect(blocks[0]?.reason).toBe('Republic Day');
  });

  it('asks_why_in_a_dialog_before_declining_a_request', async () => {
    const decisions: unknown[] = [];
    const waiting: Reservation = {
      ...reservation,
      id: '55555555-5555-4555-8555-555555555555',
      kind: 'practice',
      state: 'requested',
      title: 'Practice',
    };
    server.use(
      serveApi('/api/planner/calendar', [waiting]),
      http.post('*/api/planner/reservations/:id/decide', async ({ request }) => {
        decisions.push(await request.json());
        return HttpResponse.json({ ...waiting, state: 'declined' });
      }),
    );
    const { user } = renderStudio({
      plugins,
      nav: navFor('Admin', '/planner/calendar', 'GPU calendar'),
      path: '/planner/calendar',
    });

    await user.click(await screen.findByRole('button', { name: 'Decline Practice' }));
    const dialog = await screen.findByRole('dialog', { name: 'Decline Practice?' });
    expect(decisions).toEqual([]);
    await user.click(within(dialog).getByRole('button', { name: 'Decline' }));
    expect(await within(dialog).findByText('Write a short reason first.')).toBeInTheDocument();
    expect(decisions).toEqual([]);
    await user.type(within(dialog).getByLabelText('Why is this declined?'), 'The lab runs then');
    await user.click(within(dialog).getByRole('button', { name: 'Decline' }));
    await vi.waitFor(() => {
      expect(decisions).toEqual([{ approve: false, reason: 'The lab runs then', overrideBlocks: false }]);
    });
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
  });

  it('shows_a_long_block_on_every_day_it_covers', async () => {
    server.use(
      serveApi('/api/planner/calendar', [
        {
          ...reservation,
          kind: 'block',
          title: 'Maintenance',
          startsAt: '2027-01-05T04:30:00Z',
          endsAt: '2027-01-07T04:30:00Z',
        },
      ]),
    );
    renderStudio({
      plugins,
      nav: navFor('Admin', '/planner/calendar', 'GPU calendar'),
      path: '/planner/calendar',
    });
    expect(
      within(await screen.findByRole('region', { name: 'Tue 5 Jan' })).getByText('From 10:00'),
    ).toBeInTheDocument();
    expect(within(screen.getByRole('region', { name: 'Wed 6 Jan' })).getByText('All day')).toBeInTheDocument();
    expect(within(screen.getByRole('region', { name: 'Thu 7 Jan' })).getByText('Until 10:00')).toBeInTheDocument();
    expect(
      within(screen.getByRole('region', { name: 'Fri 8 Jan' })).queryByText('Maintenance'),
    ).not.toBeInTheDocument();
  });

  it('says_so_when_the_week_is_empty', async () => {
    server.use(serveApi('/api/planner/calendar', []));
    renderStudio({
      plugins,
      nav: navFor('Admin', '/planner/calendar', 'GPU calendar'),
      path: '/planner/calendar',
    });
    expect(await screen.findByRole('heading', { name: 'Nothing on the calendar this week' })).toBeInTheDocument();
  });
});

describe('practice requests', () => {
  it('requests_a_slot_and_shows_its_status', async () => {
    const requests: PersonalRequest[] = [];
    server.use(
      serveApi('/api/planner/calendar', []),
      http.post('*/api/planner/requests', async ({ request }) => {
        const body = (await request.json()) as PersonalRequest;
        requests.push(body);
        return HttpResponse.json({
          ...reservation,
          kind: body.kind,
          state: 'requested',
          title: 'Practice',
        });
      }),
    );
    const { user } = renderStudio({
      plugins,
      nav: navFor('Student', '/planner/practice', 'Practice requests'),
      path: '/planner/practice',
    });

    await user.type(
      await screen.findByLabelText('Starts at'),
      '2027-01-06T10:00',
    );
    await user.type(screen.getByLabelText('Reason'), 'Revision');
    await user.click(screen.getByRole('button', { name: 'Request GPU time' }));

    const mine = await screen.findByRole('list', { name: 'My requests' });
    expect(within(mine).getByRole('listitem')).toHaveTextContent(/Practice.*Waiting for approval/);
    expect(requests[0]).toMatchObject({
      kind: 'practice',
      minutes: 30,
      reason: 'Revision',
    });
  });

  it('offers_students_no_personal_use_and_lets_them_cancel_a_request', async () => {
    const reasons: unknown[] = [];
    server.use(
      serveApi('/api/planner/practice', {
        weekMinutes: 60,
        usedMinutes: 30,
        remainingMinutes: 30,
        weekStartsAt: '2027-01-04T00:00:00Z',
        requests: [
          { ...reservation, kind: 'practice', title: 'Practice', startsAt: '2099-01-04T09:00:00Z', endsAt: '2099-01-04T09:30:00Z' },
        ],
      }),
      http.post('*/api/planner/reservations/:id/cancel', async ({ request }) => {
        reasons.push(await request.json());
        return HttpResponse.json({ ...reservation, state: 'cancelled' });
      }),
    );
    const { user } = renderStudio({
      plugins,
      nav: navFor('Student', '/planner/practice', 'Practice requests'),
      path: '/planner/practice',
    });
    await user.click(await screen.findByRole('button', { name: /^Cancel Practice/ }));
    expect(screen.queryByRole('radio', { name: /Personal use/ })).not.toBeInTheDocument();
    const dialog = await screen.findByRole('dialog', { name: 'Cancel Practice?' });
    await user.type(within(dialog).getByLabelText('Reason'), 'I have a test');
    await user.click(within(dialog).getByRole('button', { name: 'Cancel booking' }));
    expect(await screen.findByText('Practice is cancelled.')).toBeInTheDocument();
    expect(reasons).toEqual([{ reason: 'I have a test' }]);
  });

  it('says_when_the_weekly_practice_limit_is_reached', async () => {
    server.use(
      serveApi('/api/planner/calendar', []),
      http.post('*/api/planner/requests', () =>
        HttpResponse.json(
          {
            code: 'practice_limit',
            message:
              'Practice is limited to 60 minutes a week; you have 0 minutes left this week.',
          },
          { status: 409 },
        ),
      ),
    );
    const { user } = renderStudio({
      plugins,
      nav: navFor('Student', '/planner/practice', 'Practice requests'),
      path: '/planner/practice',
    });

    await user.type(
      await screen.findByLabelText('Starts at'),
      '2027-01-06T10:00',
    );
    await user.click(screen.getByRole('button', { name: 'Request GPU time' }));

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'limited to 60 minutes a week',
    );
  });
});

const liveId = '44444444-4444-4444-8444-444444444444';
const ana = '55555555-5555-4555-8555-555555555555';
const ben = '66666666-6666-4666-8666-666666666666';

const liveClass: LiveClass = {
  reservationId: liveId,
  title: 'Image classification',
  labId,
  cohortId,
  startsAt: '2027-01-04T09:00:00Z',
  endsAt: '2027-01-04T12:00:00Z',
  running: true,
  stuckMinutes: 10,
  counts: { notJoined: 0, onCpu: 0, onGpu: 1, waiting: 0, stuck: 1, finished: 0 },
  students: [
    {
      userId: ana,
      name: 'Ana Generated',
      rollNumber: 'R01',
      status: 'on_gpu',
      waiting: false,
      turn: {
        id: '77777777-7777-4777-8777-777777777777',
        state: 'active',
        startsAt: '2027-01-04T09:00:00Z',
        endsAt: '2027-01-04T09:30:00Z',
      },
      lastActiveAt: '2027-01-04T09:10:00Z',
      checksRun: 2,
      failedRecently: 0,
      submitted: false,
      gpuMinutes: 10,
    },
    {
      userId: ben,
      name: 'Ben Generated',
      rollNumber: 'R02',
      status: 'stuck',
      waiting: false,
      turn: null,
      lastActiveAt: null,
      checksRun: 0,
      failedRecently: 3,
      submitted: false,
      gpuMinutes: 0,
    },
  ],
  messages: [],
};

const attendance: Attendance = {
  reservationId: liveId,
  title: 'Image classification',
  confirmedAt: null,
  confirmedBy: null,
  finalisedAt: null,
  rows: [
    {
      userId: ana,
      name: 'Ana Generated',
      rollNumber: 'R01',
      auto: { present: true, completed: false },
      autoStatus: 'present',
      status: 'present',
      present: true,
      completed: false,
      cpuMinutes: 20,
      gpuMinutes: 10,
      checksRun: 2,
      submitted: false,
      note: '',
      correctedBy: null,
      correctedByName: null,
      confirmedBy: null,
      confirmedByName: null,
      confirmedAt: null,
    },
    {
      userId: ben,
      name: 'Ben Generated',
      rollNumber: 'R02',
      auto: { present: false, completed: false },
      autoStatus: 'joined',
      status: 'joined',
      present: false,
      completed: false,
      cpuMinutes: 0,
      gpuMinutes: 0,
      checksRun: 0,
      submitted: false,
      note: '',
      correctedBy: null,
      correctedByName: null,
      confirmedBy: null,
      confirmedByName: null,
      confirmedAt: null,
    },
  ],
};

describe('live class', () => {
  it('shows_each_student_status_and_messages_and_extends', async () => {
    const messages: unknown[] = [];
    const extended: unknown[] = [];
    const swapped: unknown[] = [];
    server.use(
      serveApi(`/api/planner/reservations/${liveId}/live`, liveClass),
      serveApi(`/api/planner/reservations/${liveId}/attendance`, attendance),
      http.post(`*/api/planner/reservations/${liveId}/live/messages`, async ({ request }) => {
        const body = (await request.json()) as { studentId: string; body: string };
        messages.push(body);
        return HttpResponse.json({
          id: '88888888-8888-4888-8888-888888888888',
          reservationId: liveId,
          studentId: body.studentId,
          senderId: ana,
          title: 'Image classification',
          body: body.body,
          sentAt: '2027-01-04T09:12:00Z',
        });
      }),
      http.post(`*/api/planner/reservations/${liveId}/live/extend`, async ({ request }) => {
        extended.push(await request.json());
        return HttpResponse.json({ endsAt: '2027-01-04T09:40:00Z' });
      }),
      http.post(`*/api/planner/reservations/${liveId}/live/swap`, async ({ request }) => {
        swapped.push(await request.json());
        return HttpResponse.json(
          { code: 'calendar_conflict', message: 'A turn that has started cannot be swapped.' },
          { status: 409 },
        );
      }),
    );
    const { user } = renderStudio({
      plugins,
      nav: navFor('Faculty', '/planner/live', 'Live class'),
      path: `/planner/live/${liveId}`,
    });

    const table = await screen.findByRole('table', { name: 'Students' });
    expect(within(table).getByText('On GPU')).toBeInTheDocument();
    expect(within(table).getByText('Stuck')).toBeInTheDocument();
    await user.click(within(table).getByRole('button', { name: 'Help Ana Generated' }));
    expect(screen.getByRole('link', { name: 'View notebook (read-only)' })).toHaveAttribute(
      'href',
      `/notebooks/${labId}/students/${ana}`,
    );
    await user.type(screen.getByLabelText('Message'), 'Lower the batch size.');
    await user.click(screen.getByRole('button', { name: 'Send message' }));
    expect(await screen.findByText('Message sent to Ana Generated.')).toBeInTheDocument();
    expect(messages).toEqual([{ studentId: ana, body: 'Lower the batch size.' }]);

    await user.clear(screen.getByLabelText('Minutes'));
    await user.type(screen.getByLabelText('Minutes'), '10');
    await user.click(screen.getByRole('button', { name: 'Extend turn' }));
    expect(await screen.findByText(/The turn now ends at/)).toBeInTheDocument();
    expect(extended).toEqual([{ studentId: ana, minutes: 10 }]);

    await user.selectOptions(screen.getByLabelText('Swap turns with'), ben);
    await user.click(screen.getByRole('button', { name: 'Swap turns' }));
    expect(await screen.findByText('A turn that has started cannot be swapped.')).toBeInTheDocument();
    expect(swapped).toEqual([{ firstStudentId: ana, secondStudentId: ben }]);
  });

  it('filters_a_large_class_by_status_and_search_with_stuck_students_first', async () => {
    const [anaRow, benRow] = liveClass.students;
    const many = Array.from({ length: 30 }, (_, index) => ({
      ...(index === 29 ? benRow : anaRow),
      userId: `person-${String(index)}`,
      name: `Student ${String(index)}`,
      rollNumber: `R${String(index).padStart(3, '0')}`,
    }));
    server.use(
      serveApi(`/api/planner/reservations/${liveId}/live`, { ...liveClass, students: many }),
      serveApi(`/api/planner/reservations/${liveId}/attendance`, attendance),
    );
    const { user } = renderStudio({
      plugins,
      nav: navFor('Faculty', '/planner/live', 'Live class'),
      path: `/planner/live/${liveId}`,
    });
    const table = await screen.findByRole('table', { name: 'Students' });
    expect(within(table).getAllByRole('row')).toHaveLength(21);
    expect(within(table).getAllByRole('row')[1]).toHaveTextContent('Student 29');
    await user.click(screen.getByRole('button', { name: 'Show all 30' }));
    expect(within(table).getAllByRole('row')).toHaveLength(31);

    await user.click(screen.getByRole('button', { name: /^Stuck/ }));
    expect(within(table).getAllByRole('row')).toHaveLength(2);
    await user.click(screen.getByRole('button', { name: /^Stuck/ }));
    await user.type(screen.getByLabelText('Find in this class'), 'r007');
    expect(within(table).getAllByRole('row')).toHaveLength(2);
    expect(within(table).getByText('Student 7')).toBeInTheDocument();
  });

  it('corrects_and_confirms_attendance', async () => {
    const saved: unknown[] = [];
    server.use(
      serveApi(`/api/planner/reservations/${liveId}/live`, liveClass),
      serveApi(`/api/planner/reservations/${liveId}/attendance`, attendance),
      http.put(`*/api/planner/reservations/${liveId}/attendance`, async ({ request }) => {
        saved.push(await request.json());
        return HttpResponse.json({
          ...attendance,
          confirmedAt: '2027-01-04T12:05:00Z',
          confirmedBy: ana,
          rows: attendance.rows.map((row) =>
            row.userId === ben
              ? { ...row, present: true, status: 'present' as const, correctedBy: ana }
              : row,
          ),
        });
      }),
    );
    const { user } = renderStudio({
      plugins,
      nav: navFor('Faculty', '/planner/live', 'Live class'),
      path: `/planner/live/${liveId}`,
    });

    const present = await screen.findByRole('checkbox', { name: 'Ben Generated present' });
    expect(present).not.toBeChecked();
    expect(screen.getByText('Joined only')).toBeInTheDocument();
    expect(screen.getAllByText('Automatic')).toHaveLength(2);
    expect(screen.getByRole('checkbox', { name: 'Ana Generated present' })).toBeChecked();
    await user.click(present);
    await user.type(screen.getByRole('textbox', { name: 'Ben Generated note' }), 'Used a lab PC');
    await user.click(screen.getByRole('button', { name: 'Confirm attendance' }));
    const dialog = await screen.findByRole('dialog', { name: 'Confirm attendance for 2 students?' });
    expect(saved).toEqual([]);
    await user.click(within(dialog).getByRole('button', { name: 'Confirm for the class' }));
    expect(await screen.findByText('Attendance confirmed.')).toBeInTheDocument();
    expect(saved).toEqual([
      {
        entries: [
          {
            userId: ben,
            present: true,
            completed: false,
            note: 'Used a lab PC',
            autoSeen: { present: false, completed: false },
          },
        ],
        confirm: true,
      },
    ]);
    expect(await screen.findByText(/^Confirmed /)).toBeInTheDocument();
    expect(screen.getByText('Corrected by mentor (automatic: Joined only)')).toBeInTheDocument();
  });

  it('lists_the_labs_a_mentor_can_run', async () => {
    server.use(
      serveApi('/api/people/teaching/cohorts', { cohorts: [] }),
      serveApi('/api/planner/live', {
        classes: [
          {
            reservationId: liveId,
            title: 'Image classification',
            cohortId,
            startsAt: '2027-01-04T09:00:00Z',
            endsAt: '2027-01-04T12:00:00Z',
            running: true,
          },
        ],
      }),
    );
    renderStudio({
      plugins,
      nav: navFor('Faculty', '/planner/live', 'Live class'),
      path: '/planner/live',
    });
    expect(await screen.findByRole('link', { name: 'Image classification' })).toHaveAttribute(
      'href',
      `/planner/live/${liveId}`,
    );
    expect(screen.getByText('Running')).toBeInTheDocument();
  });
});

describe('practice allowance', () => {
  it('shows_minutes_used_and_left_and_why_a_request_was_declined', async () => {
    server.use(
      serveApi('/api/planner/calendar', []),
      serveApi('/api/planner/practice', {
        weekMinutes: 60,
        usedMinutes: 20,
        remainingMinutes: 40,
        weekStartsAt: '2027-01-04T00:00:00Z',
        requests: [
          { ...reservation, kind: 'practice', state: 'declined', title: 'Practice', reason: 'The lab is full' },
        ],
      }),
    );
    renderStudio({
      plugins,
      nav: navFor('Student', '/planner/practice', 'Practice requests'),
      path: '/planner/practice',
    });
    expect(await screen.findByText('20 of 60 minutes used this week')).toBeInTheDocument();
    expect(screen.getByText('40 minutes left')).toBeInTheDocument();
    const mine = screen.getByRole('list', { name: 'My requests' });
    expect(within(mine).getByText('Declined')).toBeInTheDocument();
    expect(within(mine).getByText(/Reason: The lab is full/)).toBeInTheDocument();
  });
});

describe('attendance per student and in bulk', () => {
  function serveRows(calls: unknown[], kept: string[] = []) {
    server.use(
      serveApi(`/api/planner/reservations/${liveId}/live`, liveClass),
      serveApi(`/api/planner/reservations/${liveId}/attendance`, attendance),
      http.post(`*/api/planner/reservations/${liveId}/attendance/rows`, async ({ request }) => {
        const body = (await request.json()) as {
          action: string;
          rows: { userId: string }[];
        };
        calls.push(body);
        const ids = body.rows.map((row) => row.userId).filter((id) => !kept.includes(id));
        return HttpResponse.json({
          attendance: {
            ...attendance,
            rows: attendance.rows.map((row) =>
              ids.includes(row.userId)
                ? body.action === 'confirm'
                  ? {
                      ...row,
                      confirmedAt: '2027-01-04T12:05:00Z',
                      confirmedBy: ana,
                      confirmedByName: 'Generated mentor',
                    }
                  : {
                      ...row,
                      present: body.action === 'present',
                      status: body.action === 'present' ? ('present' as const) : ('absent' as const),
                      correctedBy: ana,
                      correctedByName: 'Generated mentor',
                    }
                : row,
            ),
          },
          changed: ids,
          kept,
        });
      }),
    );
    return renderStudio({
      plugins,
      nav: navFor('Faculty', '/planner/live', 'Live class'),
      path: `/planner/live/${liveId}`,
    });
  }

  it('confirms_one_student_and_shows_who_confirmed', async () => {
    const calls: unknown[] = [];
    const { user } = serveRows(calls);
    await user.click(await screen.findByRole('button', { name: 'Confirm Ben Generated' }));
    expect(await screen.findByText('1 student confirmed.')).toBeInTheDocument();
    expect(calls).toEqual([
      {
        action: 'confirm',
        rows: [
          { userId: ben, present: false, completed: false, correctedBy: null, confirmedBy: null },
        ],
      },
    ]);
    expect(screen.getByText(/^Mentor confirmed: Generated mentor, /)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Confirm Ben Generated' })).toBeDisabled();
    expect(
      screen.getByRole('button', { name: 'Return Ben Generated to automatic' }),
    ).toBeInTheDocument();
  });

  it('saves_typed_corrections_before_confirming_a_row', async () => {
    const calls: { rows: { userId: string; present: boolean }[] }[] = [];
    const saved: unknown[] = [];
    const { user } = serveRows(calls);
    server.use(
      http.put(`*/api/planner/reservations/${liveId}/attendance`, async ({ request }) => {
        saved.push(await request.json());
        return HttpResponse.json({
          ...attendance,
          rows: attendance.rows.map((row) => (row.userId === ben ? { ...row, present: true, correctedBy: ana } : row)),
        });
      }),
    );
    await user.click(await screen.findByRole('checkbox', { name: 'Ben Generated present' }));
    await user.click(screen.getByRole('button', { name: 'Confirm Ben Generated' }));
    expect(await screen.findByText('1 student confirmed.')).toBeInTheDocument();
    expect(saved).toMatchObject([{ confirm: false, entries: [{ userId: ben, present: true }] }]);
    expect(calls[0]?.rows[0]).toMatchObject({ userId: ben, present: true, correctedBy: ana });
  });

  it('returns_a_corrected_row_to_automatic', async () => {
    const calls: { action: string }[] = [];
    const { user } = serveRows(calls);
    server.use(
      serveApi(`/api/planner/reservations/${liveId}/attendance`, {
        ...attendance,
        rows: attendance.rows.map((row) =>
          row.userId === ben ? { ...row, present: true, correctedBy: ana, correctedByName: 'Generated co-mentor' } : row,
        ),
      }),
    );
    expect(await screen.findByText('Corrected by Generated co-mentor (automatic: Joined only)')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Return Ben Generated to automatic' }));
    expect(await screen.findByText('1 student back to automatic.')).toBeInTheDocument();
    expect(calls.map((call) => call.action)).toEqual(['automatic']);
  });

  it('selects_all_or_filtered_and_applies_bulk_actions', async () => {
    const calls: { action: string; rows: { userId: string }[] }[] = [];
    const { user } = serveRows(calls);
    const confirmSelected = await screen.findByRole('button', { name: 'Confirm selected' });
    expect(confirmSelected).toBeDisabled();
    await user.click(screen.getByRole('checkbox', { name: 'Select all' }));
    expect(screen.getByText('2 students selected')).toBeInTheDocument();
    expect(screen.getByRole('checkbox', { name: 'Select Ana Generated' })).toBeChecked();
    await user.click(screen.getByRole('button', { name: 'Mark selected present' }));
    expect(await screen.findByText('2 students marked present.')).toBeInTheDocument();
    expect(calls[0]?.action).toBe('present');
    expect(calls[0]?.rows.map((row) => row.userId)).toEqual([ana, ben]);

    await user.type(screen.getByLabelText('Find a student'), 'R02');
    expect(screen.queryByRole('checkbox', { name: 'Select Ana Generated' })).not.toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Select filtered (1)' }));
    expect(screen.getByText('1 student selected')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Mark selected absent' }));
    expect(await screen.findByText('1 student marked absent.')).toBeInTheDocument();
    expect(calls[1]).toMatchObject({ action: 'absent', rows: [{ userId: ben }] });
  });

  it('reports_rows_kept_because_someone_else_corrected_them', async () => {
    const calls: unknown[] = [];
    const { user } = serveRows(calls, [ana]);
    await user.click(await screen.findByRole('checkbox', { name: 'Select all' }));
    await user.click(screen.getByRole('button', { name: 'Confirm selected' }));
    expect(
      await screen.findByText(/1 student confirmed\. 1 student kept: someone else corrected them meanwhile/),
    ).toBeInTheDocument();
    expect(screen.getByText('1 student selected')).toBeInTheDocument();
  });

  it('works_from_the_keyboard', async () => {
    const calls: { action: string; rows: { userId: string }[] }[] = [];
    const { user } = serveRows(calls);
    const select = await screen.findByRole('checkbox', { name: 'Select Ben Generated' });
    select.focus();
    await user.keyboard(' ');
    expect(select).toBeChecked();
    const confirmSelected = screen.getByRole('button', { name: 'Confirm selected' });
    confirmSelected.focus();
    await user.keyboard('{Enter}');
    expect(await screen.findByText('1 student confirmed.')).toBeInTheDocument();
    expect(calls[0]?.rows.map((row) => row.userId)).toEqual([ben]);
    const rowConfirm = screen.getByRole('button', { name: 'Confirm Ana Generated' });
    rowConfirm.focus();
    await user.keyboard(' ');
    await vi.waitFor(() => {
      expect(calls).toHaveLength(2);
    });
    expect(calls[1]?.rows.map((row) => row.userId)).toEqual([ana]);
  });

  it('offers_no_return_to_automatic_once_attendance_is_final', async () => {
    server.use(
      serveApi(`/api/planner/reservations/${liveId}/live`, liveClass),
      serveApi(`/api/planner/reservations/${liveId}/attendance`, {
        ...attendance,
        finalisedAt: '2027-01-04T12:30:00Z',
        rows: attendance.rows.map((row) =>
          row.userId === ben ? { ...row, present: true, correctedBy: ana } : row,
        ),
      }),
    );
    renderStudio({
      plugins,
      nav: navFor('Faculty', '/planner/live', 'Live class'),
      path: `/planner/live/${liveId}`,
    });
    expect(await screen.findByRole('button', { name: 'Confirm Ben Generated' })).toBeEnabled();
    expect(
      screen.queryByRole('button', { name: 'Return Ben Generated to automatic' }),
    ).not.toBeInTheDocument();
  });
});
