import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ShellNav } from '../../api/client';
import { serveApi } from '../../mocks/handlers';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import type { LabPlan, PlanOverrides, Reservation } from './api';

const nav: ShellNav = {
  person: { display_name: 'Generated tester', roles: ['Admin'] },
  sections: [
    { title: null, entries: [{ plugin: 'home', path: '/', label: 'Home' }] },
    {
      title: 'Planner',
      entries: [{ plugin: 'planner', path: '/planner/calendar', label: 'GPU calendar' }],
    },
  ],
};

const id = '33333333-3333-4333-8333-333333333333';

const lab: Reservation = {
  id,
  kind: 'lab',
  state: 'confirmed',
  title: 'Image classification',
  cohortId: '11111111-1111-4111-8111-111111111111',
  assignmentId: null,
  userId: null,
  startsAt: '2027-01-04T09:00:00Z',
  endsAt: '2027-01-04T11:00:00Z',
  students: 60,
  gpuMinutesNeeded: 1440,
  gpuMinutesOffered: 3840,
  slotsPerStudent: 1,
  seriesId: null,
  reason: '',
};

function rows(groups: number, turn: number, changeover = 5) {
  return Array.from({ length: groups }, (_, index) => ({
    group: index + 1,
    startsAt: new Date(Date.parse(lab.startsAt) + index * turn * 60_000).toISOString(),
    endsAt: new Date(Date.parse(lab.startsAt) + (index * turn + turn - changeover) * 60_000).toISOString(),
    workingMinutes: turn - changeover,
    students: Math.ceil(60 / groups),
  }));
}

function plan(groups: number, turn: number, extra: Partial<LabPlan> = {}): LabPlan {
  return {
    reservationId: id,
    title: lab.title,
    startsAt: lab.startsAt,
    labMinutes: 120,
    students: 60,
    started: false,
    overrides: {},
    automatic: { studentsPerShare: 4, groups: 2, turnMinutes: 60, changeoverMinutes: 5, seats: 32 },
    studentsPerShare: 4,
    groups,
    turnMinutes: turn,
    workingMinutes: turn - 5,
    changeoverMinutes: 5,
    seats: 32,
    gpuMinutesPerStudent: 24,
    gpuMinutesNeeded: 1440,
    gpuMinutesOffered: 3840,
    rows: rows(groups, turn),
    decision: { outcome: 'approved' },
    memoryWarning: null,
    needsReason: false,
    mayPack: true,
    warnings: [],
    ...extra,
  };
}

describe('lab plan dialog', () => {
  beforeEach(() => {
    vi.useFakeTimers({ toFake: ['Date'], now: new Date('2027-01-05T06:00:00Z') });
  });

  afterEach(() => {
    vi.useRealTimers();
  });

  it('previews_four_groups_live_and_saves_them', async () => {
    const previews: PlanOverrides[] = [];
    const saved: PlanOverrides[] = [];
    server.use(
      serveApi('/api/planner/calendar', [lab]),
      serveApi(`/api/planner/reservations/${id}/plan`, plan(2, 60)),
      http.post('*/api/planner/reservations/:id/plan/preview', async ({ request }) => {
        const body = (await request.json()) as PlanOverrides;
        previews.push(body);
        return HttpResponse.json(body.groups === 4 ? plan(4, 30) : plan(2, 60));
      }),
      http.put('*/api/planner/reservations/:id/plan', async ({ request }) => {
        saved.push((await request.json()) as PlanOverrides);
        return HttpResponse.json(plan(4, 30));
      }),
    );
    const { user } = renderStudio({ plugins, nav, path: '/planner/calendar' });

    await user.click(await screen.findByRole('button', { name: 'Plan Image classification' }));
    const dialog = await screen.findByRole('dialog', { name: 'Plan Image classification' });
    expect(await within(dialog).findAllByText('Group 2')).not.toHaveLength(0);
    await user.type(within(dialog).getByLabelText('Groups'), '4');
    expect(await within(dialog).findByText('Group 4', {}, { timeout: 3000 })).toBeInTheDocument();
    expect(within(dialog).getAllByText('25').length).toBeGreaterThan(0);
    await user.click(within(dialog).getByRole('button', { name: 'Save plan' }));
    await vi.waitFor(() => {
      expect(saved).toHaveLength(1);
    });
    expect(saved[0]?.groups).toBe(4);
    expect(saved[0]?.studentsPerShare).toBeNull();
    expect(previews.some((body) => body.groups === 4)).toBe(true);
    await vi.waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    });
  });

  it('warns_about_memory_and_asks_why_before_packing_more_students', async () => {
    const saved: PlanOverrides[] = [];
    const packed = plan(2, 60, {
      studentsPerShare: 4,
      needsReason: true,
      memoryWarning: 'The trial run used 20000 MB of GPU memory.',
    });
    server.use(
      serveApi('/api/planner/calendar', [lab]),
      serveApi(`/api/planner/reservations/${id}/plan`, plan(2, 60, { studentsPerShare: 1 })),
      http.post('*/api/planner/reservations/:id/plan/preview', async ({ request }) => {
        const body = (await request.json()) as PlanOverrides;
        return HttpResponse.json(body.studentsPerShare === 4 ? packed : plan(2, 60));
      }),
      http.put('*/api/planner/reservations/:id/plan', async ({ request }) => {
        saved.push((await request.json()) as PlanOverrides);
        return HttpResponse.json(packed);
      }),
    );
    const { user } = renderStudio({ plugins, nav, path: '/planner/calendar' });

    await user.click(await screen.findByRole('button', { name: 'Plan Image classification' }));
    const dialog = await screen.findByRole('dialog', { name: 'Plan Image classification' });
    await user.selectOptions(within(dialog).getByLabelText('Students per GPU share'), '4');
    expect(await within(dialog).findByText(/20000 MB/, {}, { timeout: 3000 })).toBeInTheDocument();
    const save = within(dialog).getByRole('button', { name: 'Save plan' });
    expect(save).toBeDisabled();
    await user.type(
      within(dialog).getByLabelText('Why put more students on a share than memory allows?'),
      'Smaller model this week',
    );
    await user.click(save);
    await vi.waitFor(() => {
      expect(saved).toEqual([
        expect.objectContaining({ studentsPerShare: 4, reason: 'Smaller model this week' }),
      ]);
    });
  });

  it('refuses_to_change_a_started_lab', async () => {
    server.use(
      serveApi('/api/planner/calendar', [lab]),
      serveApi(`/api/planner/reservations/${id}/plan`, plan(2, 60, { started: true })),
      http.post('*/api/planner/reservations/:id/plan/preview', () =>
        HttpResponse.json(plan(2, 60, { started: true })),
      ),
    );
    const { user } = renderStudio({ plugins, nav, path: '/planner/calendar' });

    await user.click(await screen.findByRole('button', { name: 'Plan Image classification' }));
    const dialog = await screen.findByRole('dialog', { name: 'Plan Image classification' });
    expect(await within(dialog).findByText(/This lab has started/)).toBeInTheDocument();
    expect(within(dialog).getByRole('button', { name: 'Save plan' })).toBeDisabled();
    expect(within(dialog).getByLabelText('Groups')).toBeDisabled();
  });
});
