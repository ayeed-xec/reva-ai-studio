import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { beforeEach, describe, expect, it } from 'vitest';
import type { ShellNav } from '../../api/client';
import { failApi, serveApi } from '../../mocks/handlers';
import { r0AdminNav, r0StudentNav } from '../../mocks/navigation';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import type { components } from '../../api/schema';
import type { ClusterAction, ClusterActionRecord, ClusterPlan, ClusterProgram, ClusterRun, ClusterServer } from './api';

type ClusterApplyRequest = components['schemas']['ClusterApplyRequest'];
type ClusterProgramDetail = components['schemas']['ClusterProgramDetail'];
type ClusterServerDetail = components['schemas']['ClusterServerDetail'];

const nav: ShellNav = {
  ...r0AdminNav,
  sections: r0AdminNav.sections.map((section) =>
    section.title === 'Administration'
      ? {
          ...section,
          entries: [...section.entries, { plugin: 'clusterops', path: '/clusterops', label: 'Cluster console' }],
        }
      : section,
  ),
};

const lakshmi = { id: '0190c4a2-1111-7000-8000-000000000001', display_name: 'Lakshmi Anand' };

const worker: ClusterServerDetail = {
  name: 'worker-2',
  group: 'student',
  ready: true,
  takes_new_work: true,
  warnings: [],
  gpus: [{ resource: 'nvidia.com/mig-2g.48gb', label: 'GPU share (48 GB)', total: 4, in_use: 3 }],
  programs: 2,
  running: [
    { namespace: 'students', name: 'notebook-diya', health: 'running', gpus: 1, moves_when_emptied: true },
    { namespace: 'gpu-operator', name: 'gpu-driver', health: 'running', gpus: 0, moves_when_emptied: false },
  ],
};

const drainPlan: ClusterPlan = {
  action: { kind: 'drain', server: 'worker-2' },
  risk: 'high',
  summary: 'Move all work off worker-2',
  impact: ['Stops new work starting on worker-2.', 'Moves 1 program to other servers: notebook-diya.'],
  before: { unschedulable: false },
  after: { unschedulable: true, programs: [] },
  fingerprint: 'f1',
  confirm_by_typing: 'worker-2',
  dry_run_only: false,
  steps: [],
};

function record(outcome: ClusterActionRecord['outcome'], detail: string): ClusterActionRecord {
  return {
    id: '0190c4a2-5555-7000-8000-000000000005',
    by: lakshmi,
    kind: 'drain',
    target: 'worker-2',
    reason: 'Replacing a fan',
    risk: 'high',
    outcome,
    detail,
    before: {},
    after: {},
    at: '2026-12-02T10:00:00Z',
  };
}

function previewOf(plan: ClusterPlan) {
  return http.post('*/api/clusterops/actions/preview', async ({ request }) => {
    const body = (await request.json()) as { action: ClusterAction };
    return HttpResponse.json({ ...plan, action: body.action });
  });
}

function healthOf(servers: ClusterServer[], programs: ClusterProgram[]) {
  return [
    serveApi('/api/clusterops/nodes', { servers }),
    serveApi('/api/clusterops/troubleshoot/programs', { programs, services: [] }),
    serveApi('/api/clusterops/monitoring/alerts', { alerts: [] }),
  ];
}

describe('cluster console', () => {
  beforeEach(() => {
    server.use(
      ...healthOf([], []),
      serveApi('/api/clusterops/readiness', {
        dry_run_only: false,
        ready_to_leave_practice: true,
        helper_image: 'reva-helper:1.4',
        data_dir: '/mnt/reva-data',
        findings: [],
      }),
    );
  });

  it('shows_the_ready_areas_and_what_is_still_done_in_rancher', async () => {
    server.use(
      serveApi('/api/clusterops/areas', {
        dry_run_only: true,
        areas: [
          { id: 'nodes', title: 'Servers and GPUs', purpose: 'Pause servers and see GPU use.', tasks: 9, ready: true },
          { id: 'access', title: 'People and access', purpose: 'Who can sign in.', tasks: 12, ready: false },
        ],
      }),
      serveApi('/api/clusterops/readiness', {
        dry_run_only: true,
        ready_to_leave_practice: false,
        helper_image: 'python:3.12-slim',
        data_dir: '/mnt/reva-data',
        findings: [
          {
            id: 'helper_tool',
            label: 'The helper image has the download tool',
            verdict: 'blocked',
            detail: 'python:3.12-slim is not the studio helper image.',
          },
          {
            id: 'rbac',
            label: 'The studio cluster account has the permissions it needs',
            verdict: 'ready',
            detail: 'All 13 checks passed.',
          },
        ],
      }),
    );
    renderStudio({ plugins, nav, path: '/clusterops' });

    expect(await screen.findByRole('link', { name: 'Open servers and gpus' })).toBeInTheDocument();
    const bar = screen.getByRole('note', { name: 'Console practice mode' });
    expect(bar).toHaveTextContent(/nothing is sent to the cluster/);
    expect(bar).toHaveTextContent(/Fine-tuning, bookings and the training queue are not part of practice mode/);
    expect(screen.getByRole('link', { name: 'Open people and access' })).toHaveAttribute('href', '/admin/users');
    expect(screen.queryByText(/Still done in Rancher for now/)).not.toBeInTheDocument();
    const console = screen.getByRole('navigation', { name: 'Cluster console' });
    expect(within(console).getAllByRole('group').map((group) => group.getAttribute('aria-label'))).toEqual([
      'Health',
      'Models',
      'Storage',
      'Sessions',
      'History',
    ]);
    expect(within(within(console).getByRole('group', { name: 'Models' })).getByRole('link', { name: 'Model files' })).toBeInTheDocument();
    const checks = await screen.findByRole('list', { name: 'Readiness checks' });
    expect(within(checks).getByText('Blocks')).toBeInTheDocument();
    expect(within(checks).getByText(/is not the studio helper image/)).toBeInTheDocument();
    expect(screen.getByText(/Fix what blocks below before practice mode is turned off/)).toBeInTheDocument();
  });

  it('says_at_a_glance_what_is_wrong_and_offers_the_first_thing_to_open', async () => {
    server.use(
      ...healthOf([{ ...worker, ready: false }], [
        {
          namespace: 'reva-inference',
          name: 'student-llm',
          server: 'worker-2',
          restarts: 14,
          health: 'crashing',
          problem: 'It ran out of GPU memory.',
        },
      ]),
    );
    renderStudio({ plugins, nav, path: '/clusterops' });

    const health = await screen.findByRole('list', { name: 'Cluster health' });
    expect(await within(health).findByText('1 in trouble')).toBeInTheDocument();
    expect(within(health).getByText('student-llm.')).toBeInTheDocument();
    expect(await within(health).findByText(/Not answering: worker-2/)).toBeInTheDocument();
    expect(await within(health).findByText('None firing')).toBeInTheDocument();
    expect(within(health).getByRole('link', { name: 'See programs' })).toHaveAttribute('href', '/clusterops/problems');
  });

  it('never_calls_an_unread_part_of_the_cluster_healthy', async () => {
    server.use(failApi('/api/clusterops/monitoring/alerts', 502, 'Prometheus is silent.'), ...healthOf([worker], []));
    renderStudio({ plugins, nav, path: '/clusterops' });

    const health = await screen.findByRole('list', { name: 'Cluster health' });
    expect(await within(health).findByText('All answering')).toBeInTheDocument();
    expect(await within(health).findByText('Not known')).toBeInTheDocument();
    expect(within(health).queryByText('None firing')).not.toBeInTheDocument();
  });

  it('puts_programs_in_trouble_first_and_folds_the_healthy_ones', async () => {
    const program = { namespace: 'students', server: 'worker-2', restarts: 0, problem: null };
    server.use(
      ...healthOf([worker], [
        { ...program, name: 'studio-hub', health: 'running' },
        { ...program, name: 'notebook-diya', health: 'waiting', problem: 'No free GPU share of this size.' },
      ]),
    );
    const { user } = renderStudio({ plugins, nav, path: '/clusterops/problems' });

    const stuck = await screen.findByRole('list', { name: 'Programs in trouble' });
    expect(within(stuck).getByText('No free GPU share of this size.')).toBeInTheDocument();
    expect(screen.queryByText('studio-hub')).not.toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Show healthy programs (1)' }));
    expect(screen.getByRole('link', { name: 'Open studio-hub' })).toBeInTheDocument();
  });

  it('shows_the_practice_bar_on_every_console_page_not_only_the_overview', async () => {
    server.use(
      serveApi('/api/clusterops/areas', { dry_run_only: true, areas: [] }),
      serveApi('/api/clusterops/nodes', { servers: [worker] }),
    );
    renderStudio({ plugins, nav, path: '/clusterops/servers' });

    expect(await screen.findByRole('note', { name: 'Console practice mode' })).toHaveTextContent(
      /Practice mode:/,
    );
  });

  it('shortens_pinned_image_names_and_keeps_the_digest_in_a_tooltip', async () => {
    const image = 'ghcr.io/ayeed-xec/reva-helper:1.4@sha256:0123456789abcdef';
    server.use(
      serveApi('/api/clusterops/readiness', {
        dry_run_only: true,
        ready_to_leave_practice: true,
        helper_image: image,
        data_dir: '/mnt/reva-data',
        findings: [
          { id: 'helper_tool', label: 'The helper image has the download tool', verdict: 'ready', detail: `${image} is the studio's helper image, pinned by digest.` },
        ],
      }),
    );
    renderStudio({ plugins, nav, path: '/clusterops' });

    const checks = await screen.findByRole('list', { name: 'Readiness checks' });
    expect(within(checks).getByText('reva-helper:1.4')).toHaveAttribute('title', image);
    expect(screen.queryByText(image)).not.toBeInTheDocument();
  });

  it('folds_the_system_spaces_away_until_asked', async () => {
    server.use(
      serveApi('/api/clusterops/namespaces', {
        spaces: [
          { name: 'reva-inference', watched: true, programs: 4, in_trouble: 0, gpus_in_use: 2 },
          { name: 'kube-system', watched: false, programs: 12, in_trouble: 0, gpus_in_use: 0 },
          { name: 'cattle-monitoring-system', watched: false, programs: 6, in_trouble: 0, gpus_in_use: 0 },
        ],
      }),
    );
    const { user } = renderStudio({ plugins, nav, path: '/clusterops/spaces' });

    const spaces = await screen.findByRole('table', { name: 'Spaces' });
    expect(within(spaces).getByText('reva-inference')).toBeInTheDocument();
    expect(screen.queryByText('kube-system')).not.toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Show system spaces (2)' }));
    const system = screen.getByRole('table', { name: 'System spaces' });
    expect(within(system).getByText('kube-system')).toBeInTheDocument();
    expect(within(system).getByText('cattle-monitoring-system')).toBeInTheDocument();
  });

  it('says_in_plain_words_when_the_studio_lacks_a_cluster_permission', async () => {
    server.use(
      http.get('*/api/clusterops/namespaces', () =>
        HttpResponse.json(
          {
            code: 'cluster_permission',
            message: "REVA AI Studio's access key may not list namespaces; ask the cluster administrator to grant that permission",
          },
          { status: 502 },
        ),
      ),
    );
    const { user } = renderStudio({ plugins, nav, path: '/clusterops/spaces' });

    expect(await screen.findByText(/The studio is not allowed to read this from the cluster yet/)).toBeInTheDocument();
    const details = screen.getByText('Details');
    await user.click(details);
    expect(screen.getByText(/may not list namespaces/)).toBeVisible();
  });

  it('lists_servers_with_their_gpu_shares', async () => {
    server.use(serveApi('/api/clusterops/nodes', { servers: [worker] }));
    renderStudio({ plugins, nav, path: '/clusterops/servers' });

    const list = await screen.findByRole('list', { name: 'Servers' });
    expect(within(list).getByRole('link', { name: 'Open worker-2' })).toHaveAttribute(
      'href',
      '/clusterops/servers/worker-2',
    );
    expect(within(list).getByText('Taking new work')).toBeInTheDocument();
    expect(within(list).getByText('worker-2')).toBeInTheDocument();
    expect(within(list).getByText(/GPU share \(48 GB\)/)).toBeInTheDocument();
  });

  it('moves_work_off_a_server_after_the_name_is_typed', async () => {
    let sent: ClusterApplyRequest | undefined;
    server.use(
      serveApi('/api/clusterops/nodes/worker-2', worker),
      previewOf(drainPlan),
      http.post('*/api/clusterops/actions/apply', async ({ request }) => {
        sent = (await request.json()) as ClusterApplyRequest;
        return HttpResponse.json(record('done', 'Moved 1 program off worker-2.'));
      }),
    );
    const { user } = renderStudio({ plugins, nav, path: '/clusterops/servers/worker-2' });

    await user.click(await screen.findByRole('button', { name: 'Move all work off' }));
    const form = await screen.findByRole('form', { name: 'Move all work off worker-2' });
    const confirm = within(form).getByRole('button', { name: 'Move all work off worker-2' });
    await user.type(within(form).getByLabelText(/Why are you making this change/), 'Replacing a fan');
    expect(confirm).toBeDisabled();
    await user.type(within(form).getByLabelText('Type worker-2 to confirm'), 'worker-2');
    await user.click(confirm);

    expect(await screen.findByText('Moved 1 program off worker-2.')).toBeInTheDocument();
    expect(sent).toEqual({
      action: { kind: 'drain', server: 'worker-2' },
      fingerprint: 'f1',
      reason: 'Replacing a fan',
      typed_name: 'worker-2',
    });
  });

  it('says_why_a_change_was_refused', async () => {
    server.use(
      serveApi('/api/clusterops/nodes/worker-2', worker),
      previewOf({ ...drainPlan, risk: 'normal', confirm_by_typing: null, summary: 'Pause new work on worker-2' }),
      failApi(
        '/api/clusterops/actions/apply',
        409,
        'The server changed after you reviewed this change. Review it again.',
        'post',
      ),
    );
    const { user } = renderStudio({ plugins, nav, path: '/clusterops/servers/worker-2' });

    await user.click(await screen.findByRole('button', { name: 'Pause new work' }));
    const form = await screen.findByRole('form', { name: 'Pause new work on worker-2' });
    await user.type(within(form).getByLabelText(/Why are you making this change/), 'Maintenance');
    await user.click(within(form).getByRole('button', { name: 'Pause new work on worker-2' }));

    expect(await screen.findByRole('alert')).toHaveTextContent('The server changed after you reviewed this change.');
  });

  it('explains_why_a_program_cannot_start', async () => {
    const detail: ClusterProgramDetail = {
      namespace: 'students',
      name: 'notebook-diya',
      server: null,
      restarts: 0,
      health: 'waiting',
      problem: null,
      containers: [],
      events: [
        {
          warning: true,
          reason: 'FailedScheduling',
          message: '0/3 nodes are available: 3 Insufficient nvidia.com/mig-2g.48gb.',
          times: 4,
          at: '2026-12-02T10:00:00Z',
          explanation: 'No free GPU share of this size. It starts when one frees up.',
        },
      ],
    };
    server.use(
      serveApi('/api/clusterops/troubleshoot/programs/students/notebook-diya', detail),
      serveApi('/api/clusterops/troubleshoot/programs/students/notebook-diya/log', { log: '' }),
    );
    renderStudio({ plugins, nav, path: '/clusterops/problems/students/notebook-diya' });

    const events = await screen.findByRole('list', { name: 'Recent events' });
    expect(within(events).getByText('No free GPU share of this size. It starts when one frees up.')).toBeInTheDocument();
    expect(within(events).getByText('4 times')).toBeInTheDocument();
  });

  it('marks_a_runbook_step_done', async () => {
    const run: ClusterRun = {
      id: '0190c4a2-6666-7000-8000-000000000006',
      runbook: 'data_folders',
      title: 'Give a person the shared data folders',
      subject: 'diya',
      reason: 'New research student',
      started_by: lakshmi,
      started_at: '2026-12-02T09:00:00Z',
      steps_done: 1,
      step_count: 4,
      next_step: 'Run sudo usermod -aG reva-data diya on each server.',
      last_by: lakshmi,
      last_at: '2026-12-02T09:10:00Z',
    };
    let marked = '';
    server.use(
      serveApi('/api/clusterops/runbooks', { runbooks: [], runs: [run] }),
      http.post('*/api/clusterops/runbooks/runs/:id/next-step', ({ params }) => {
        marked = String(params.id);
        return HttpResponse.json({ ...run, steps_done: 2 });
      }),
    );
    const { user } = renderStudio({ plugins, nav, path: '/clusterops/runbooks' });

    const card = await screen.findByRole('listitem', { name: 'Give a person the shared data folders: diya' });
    expect(within(card).getByText('Step 2 of 4')).toBeInTheDocument();
    await user.click(within(card).getByRole('button', { name: 'Mark this step done' }));

    await expect.poll(() => marked).toBe(run.id);
  });

  it('shows_who_changed_what_and_why', async () => {
    server.use(
      serveApi('/api/clusterops/actions/history', {
        actions: [record('partly_done', 'Moved 1 program off worker-2. 1 stays for now.')],
      }),
    );
    renderStudio({ plugins, nav, path: '/clusterops/history' });

    const table = await screen.findByRole('table', { name: 'Changes made from the console' });
    expect(within(table).getByText('Replacing a fan')).toBeInTheDocument();
    expect(within(table).getByText('Lakshmi Anand')).toBeInTheDocument();
  });

  it('denies_a_person_without_the_console', async () => {
    renderStudio({ plugins, nav: r0StudentNav, path: '/clusterops' });

    expect(await screen.findByRole('heading', { name: 'You do not have access to this page' })).toBeInTheDocument();
  });
});
