import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it, vi } from 'vitest';
import type { ShellNav } from '../../api/client';
import { serveApi } from '../../mocks/handlers';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import type { ApprovalRule, PlannerGpu, PlannerGpuForm, PlannerSettings, PlannerShareChange } from './api';

const nav: ShellNav = {
  person: { display_name: 'Generated tester', roles: ['Admin'] },
  sections: [
    { title: null, entries: [{ plugin: 'home', path: '/', label: 'Home' }] },
    { title: 'Settings', entries: [{ plugin: 'planner', path: '/admin/settings/gpu', label: 'GPU and planning' }] },
  ],
};

const settings: PlannerSettings = {
  shareGb: 24,
  sharesPerLabGpu: 4,
  labGpus: 2,
  researchGpus: 1,
  aiAnswerGpus: 1,
  approvalThresholdPercent: 85,
  changeoverMinutes: 5,
  memoryMarginPercent: 20,
  timeMarginPercent: 20,
  gpuNoticeMinutes: 5,
  missedTurnMinutes: 5,
  disconnectHoldMinutes: 5,
  labsBorrowResearchGpu: false,
  practiceMinutesPerWeek: 60,
  requestHorizonDays: 14,
  maxOpenRequests: 3,
  aiHelpDefault: 'full',
  markAiCells: true,
  editableOnCpuUntilDue: true,
  attendanceFinalAfterMinutes: 30,
  stuckIdleMinutes: 10,
  stuckFailedRuns: 3,
  stuckFailureWindowMinutes: 10,
};

const gpu: PlannerGpu = {
  id: 'lab-a',
  node: 'node-1',
  gpuIndex: 0,
  memoryGb: 96,
  role: 'student_lab',
  inService: true,
  shares: [
    { id: 'lab-a-0', shareIndex: 0, memoryGb: 24, inService: true, bookedTurns: 2 },
    { id: 'lab-a-1', shareIndex: 1, memoryGb: 24, inService: true, bookedTurns: 0 },
  ],
};

function open() {
  return renderStudio({ plugins, nav, path: '/admin/settings/gpu' });
}

describe('GPU and planning settings', () => {
  it('lists_gpus_and_adds_one', async () => {
    const added: PlannerGpuForm[] = [];
    server.use(
      serveApi('/api/planner/gpus', [gpu]),
      http.post('*/api/planner/gpus', async ({ request }) => {
        added.push((await request.json()) as PlannerGpuForm);
        return HttpResponse.json({ ...gpu, id: 'lab-b' });
      }),
    );
    const { user } = open();
    expect(await screen.findByText('lab-a on node-1, GPU 0')).toBeInTheDocument();
    const shares = screen.getByRole('list', { name: 'Shares of lab-a' });
    expect(within(shares).getByText('2 of 2 confirmed turns ahead')).toBeInTheDocument();
    const meter = within(shares).getByRole('meter', { name: /held by lab-a-0/ });
    expect(meter).toHaveAttribute('value', '2');
    expect(meter).toHaveAttribute('max', '2');

    await user.click(screen.getByRole('button', { name: 'Add a GPU' }));
    await user.type(screen.getByLabelText('GPU name'), 'lab-b');
    await user.type(screen.getByLabelText('Node'), 'node-1');
    await user.clear(screen.getByLabelText('GPU number on the node'));
    await user.type(screen.getByLabelText('GPU number on the node'), '1');
    await user.click(screen.getByRole('button', { name: 'Add GPU' }));
    await vi.waitFor(() => { expect(added).toHaveLength(1); });
    expect(added[0]).toMatchObject({ id: 'lab-b', node: 'node-1', gpuIndex: 1, role: 'student_lab' });
  });

  it('asks_for_a_reason_before_taking_a_booked_share_out_and_sends_it', async () => {
    const changes: PlannerShareChange[] = [];
    server.use(
      serveApi('/api/planner/gpus', [gpu]),
      http.put('*/api/planner/shares/:id', async ({ request }) => {
        changes.push((await request.json()) as PlannerShareChange);
        return HttpResponse.json(gpu);
      }),
    );
    const { user } = open();
    const button = await screen.findByRole('button', { name: 'Take lab-a-0 out of service' });
    await user.click(button);
    let dialog = await screen.findByRole('dialog', { name: 'Give a reason to go ahead' });
    expect(dialog).toHaveTextContent('This share has 2 confirmed turns now or later.');
    await user.click(within(dialog).getByRole('button', { name: 'Go ahead' }));
    expect(within(dialog).getByText('Write a short reason first.')).toBeInTheDocument();
    await user.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(changes).toHaveLength(0);
    await user.click(button);
    dialog = await screen.findByRole('dialog', { name: 'Give a reason to go ahead' });
    await user.type(within(dialog).getByLabelText('Reason'), 'Card replaced');
    await user.click(within(dialog).getByRole('button', { name: 'Go ahead' }));
    await vi.waitFor(() => { expect(changes).toHaveLength(1); });
    expect(changes[0]).toEqual({ inService: false, overrideReason: 'Card replaced' });
  });

  it('marks_confirmed_policy_defaults_and_refuses_out_of_range_values', async () => {
    const saved: PlannerSettings[] = [];
    server.use(
      serveApi('/api/planner/gpus', []),
      serveApi('/api/planner/settings', settings),
      http.put('*/api/planner/settings', async ({ request }) => {
        saved.push((await request.json()) as PlannerSettings);
        return HttpResponse.json(saved[saved.length - 1]);
      }),
    );
    const { user } = open();
    await user.click(await screen.findByRole('tab', { name: 'Planning settings' }));
    const borrow = await screen.findByLabelText('Labs may borrow the research GPU');
    expect(borrow).toHaveValue('no');
    expect(screen.getAllByText('Confirmed default')).toHaveLength(4);
    expect(screen.queryByText(/Awaiting confirmation/)).not.toBeInTheDocument();
    expect(screen.getByText(/Confirmed default\. Between 0 and 10080/)).toBeInTheDocument();

    const threshold = screen.getByLabelText('Default approval threshold');
    await user.clear(threshold);
    await user.type(threshold, '150');
    expect(screen.getByRole('button', { name: 'Save planning settings' })).toBeDisabled();
    await user.clear(threshold);
    await user.type(threshold, '90');
    await user.selectOptions(borrow, 'yes');
    await user.click(screen.getByRole('button', { name: 'Save planning settings' }));
    await vi.waitFor(() => { expect(saved).toHaveLength(1); });
    expect(saved[0]).toMatchObject({ approvalThresholdPercent: 90, labsBorrowResearchGpu: true });
  });

  it('edits_the_live_class_stuck_thresholds_within_range', async () => {
    const saved: PlannerSettings[] = [];
    server.use(
      serveApi('/api/planner/gpus', []),
      serveApi('/api/planner/settings', settings),
      http.put('*/api/planner/settings', async ({ request }) => {
        saved.push((await request.json()) as PlannerSettings);
        return HttpResponse.json(saved[saved.length - 1]);
      }),
    );
    const { user } = open();
    await user.click(await screen.findByRole('tab', { name: 'Planning settings' }));
    const idle = await screen.findByLabelText('Live class: stuck after no activity for');
    expect(idle).toHaveValue(10);
    await user.clear(idle);
    await user.type(idle, '0');
    expect(screen.getByRole('button', { name: 'Save planning settings' })).toBeDisabled();
    await user.clear(idle);
    await user.type(idle, '20');
    const runs = screen.getByLabelText('Live class: stuck after failing runs');
    await user.clear(runs);
    await user.type(runs, '5');
    await user.click(screen.getByRole('button', { name: 'Save planning settings' }));
    await vi.waitFor(() => { expect(saved).toHaveLength(1); });
    expect(saved[0]).toMatchObject({ stuckIdleMinutes: 20, stuckFailedRuns: 5, stuckFailureWindowMinutes: 10 });
  });

  it('switches_a_role_between_automatic_and_manual_approval', async () => {
    const saved: ApprovalRule[][] = [];
    server.use(
      serveApi('/api/planner/gpus', []),
      serveApi('/api/planner/approval-rules', [{ roleKey: 'faculty', mode: 'automatic', thresholdPercent: 85 }]),
      http.put('*/api/planner/approval-rules', async ({ request }) => {
        saved.push((await request.json()) as ApprovalRule[]);
        return HttpResponse.json(saved[saved.length - 1]);
      }),
    );
    const { user } = open();
    await user.click(await screen.findByRole('tab', { name: 'Approval' }));
    const mentors = await screen.findByLabelText('Approval for Mentors');
    expect(mentors).toHaveValue('automatic');
    await user.selectOptions(mentors, 'manual');
    await user.click(screen.getByRole('button', { name: 'Save approval rules' }));
    await vi.waitFor(() => { expect(saved).toHaveLength(1); });
    expect(saved[0]).toContainEqual({ roleKey: 'faculty', mode: 'manual', thresholdPercent: 85 });
  });
});
