import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it } from 'vitest';
import type { ShellNav } from '../../api/client';
import { serveApi } from '../../mocks/handlers';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import type {
  BlockRequest,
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
      minutes: 180,
      repeatWeeks: 12,
    });

    await user.click(screen.getByRole('button', { name: 'Confirm booking' }));
    expect(await screen.findByText('Booked')).toBeInTheDocument();
    expect(bookings).toHaveLength(1);
    expect(screen.getByText(/Confirmed/)).toBeInTheDocument();
  });

  it('shows_alternatives_when_the_time_does_not_fit', async () => {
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
      http.post('*/api/planner/preview', () =>
        HttpResponse.json({
          ...preview,
          decision: {
            outcome: 'alternatives',
            options: [
              { kind: 'longer_lab', minutes: 240 },
              { kind: 'ask_admin' },
            ],
          },
        }),
      ),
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
  });
});

describe('gpu calendar', () => {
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

    expect(await screen.findByText('Image classification')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Approve Practice' }));
    expect(decisions).toEqual([
      { approve: true, reason: '', overrideBlocks: false },
    ]);

    await user.type(screen.getByLabelText('Block from'), '2027-01-26T00:00');
    await user.type(screen.getByLabelText('Block until'), '2027-01-27T00:00');
    await user.type(screen.getByLabelText('Reason'), 'Republic Day');
    await user.click(screen.getByRole('button', { name: 'Block this time' }));
    await screen.findByText('Image classification');
    expect(blocks).toHaveLength(1);
    expect(blocks[0]?.reason).toBe('Republic Day');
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
    expect(
      within(mine).getByText(/Practice on .*: Waiting for approval/),
    ).toBeInTheDocument();
    expect(requests[0]).toMatchObject({
      kind: 'practice',
      minutes: 30,
      reason: 'Revision',
    });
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
