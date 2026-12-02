import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it } from 'vitest';
import type { ShellNav } from '../../api/client';
import type { components } from '../../api/schema';
import { serveApi } from '../../mocks/handlers';
import { r0AdminNav } from '../../mocks/navigation';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import type { ClusterAction, ClusterPlan } from './api';

type PeopleList = components['schemas']['ClusterPeopleList'];
type SessionList = components['schemas']['ClusterSessionList'];
type SessionSettings = components['schemas']['ClusterSessionSettings'];
type StorageList = components['schemas']['ClusterStorageList'];
type RoleDefinitions = components['schemas']['ClusterRoleDefinitions'];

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

const people: PeopleList = {
  people: [
    {
      id: 'u-1',
      username: 'diya',
      display_name: 'Diya Rao',
      active: true,
      basic_sign_in_only: false,
      extra_access: [],
      roles: [{ role: 'finetune_researcher', plain: 'Can fine-tune', project: 'Fine-Tuning' }],
      other_roles: [],
      key: { present: true, last_used: '2 days ago' },
    },
  ],
  roles: [
    { role: 'inference_student', name: 'Student', plain: 'Can use the student model' },
    { role: 'finetune_researcher', name: 'Researcher', plain: 'Can fine-tune' },
  ],
};

const roleDefinitions: RoleDefinitions = {
  roles: [{ id: 'r-1', name: 'Student', plain: 'Can use the student model', built_in: false }],
  warning: 'Roles are defined in the studio role files.',
};

const sessionList: SessionList = {
  sessions: [
    {
      user: 'diya',
      state: 'Running',
      health: 'running',
      gpu_shares: 1,
      gpu_label: 'GPU share (48 GB)',
      started_at: null,
      age: '3 hours',
      home_folder: 'finetune-home-diya',
      server: 'worker-3',
      connect_command: 'ssh diya@host',
    },
  ],
  connect: { host: 'lab.example.test', port: 32222, steps: ['Open a terminal.', 'Use your own password.'] },
};

const sessionSettings: SessionSettings = {
  settings: [{ name: 'batch_size', value: '4', can_change: true, high_risk: false, note: null }],
  template: 'resources:\n  cpu: 4\n',
  template_note: 'Changing the template affects every new session.',
};

const storageList: StorageList = {
  volumes: [
    {
      namespace: 'reva-finetune',
      name: 'finetune-home-diya',
      purpose: 'researcher_home',
      purpose_words: 'A researcher home folder',
      owner: 'diya',
      status: 'Bound',
      size_gb: 50,
      requested_gb: 50,
      used_gb: 12,
      reclaim: 'retain',
      used_by: [],
      snapshots: 0,
      last_snapshot: null,
      can_expand: true,
      can_snapshot: true,
      can_delete: true,
      not_deletable_because: null,
    },
    {
      namespace: 'reva-models',
      name: 'models',
      purpose: 'shared_files',
      purpose_words: 'Shared model files',
      owner: null,
      status: 'Bound',
      size_gb: 500,
      requested_gb: 500,
      used_gb: 300,
      reclaim: 'retain',
      used_by: ['vllm'],
      snapshots: 0,
      last_snapshot: null,
      can_expand: false,
      can_snapshot: false,
      can_delete: false,
      not_deletable_because: 'Every researcher needs the shared model files.',
    },
  ],
  free_space: [{ server: 'worker-3', free_gb: 800, total_gb: 1000 }],
  longhorn_readable: true,
  usage_readable: true,
};

function plan(action: ClusterAction, summary: string): ClusterPlan {
  return {
    action,
    risk: 'normal',
    summary,
    impact: ['Nothing else changes.'],
    before: {},
    after: {},
    fingerprint: 'f',
    confirm_by_typing: null,
    dry_run_only: false,
    steps: [],
  };
}

describe('cluster console people, sessions and storage', () => {
  it('lists_people_in_plain_words_and_reviews_a_deactivation', async () => {
    let sent: ClusterAction | undefined;
    server.use(
      serveApi('/api/clusterops/access/people', people),
      serveApi('/api/clusterops/access/roles', roleDefinitions),
      http.post('*/api/clusterops/actions/preview', async ({ request }) => {
        const body = (await request.json()) as { action: ClusterAction };
        sent = body.action;
        return HttpResponse.json(plan(body.action, 'Deactivate diya'));
      }),
    );
    const { user } = renderStudio({ plugins, nav, path: '/clusterops/access' });

    const table = await screen.findByRole('table', { name: 'People' });
    expect(within(table).getByText('Can fine-tune')).toBeInTheDocument();
    expect(within(table).getByText('Access key present, last used 2 days ago')).toBeInTheDocument();
    expect(await screen.findByText('Roles are defined in the studio role files.')).toBeInTheDocument();

    await user.click(within(table).getByRole('button', { name: 'Deactivate' }));
    expect(await screen.findByRole('form', { name: 'Deactivate diya' })).toBeInTheDocument();
    expect(sent).toEqual({ kind: 'deactivate_user', username: 'diya' });
  });

  it('reviews_giving_a_role', async () => {
    let sent: ClusterAction | undefined;
    server.use(
      serveApi('/api/clusterops/access/people', people),
      serveApi('/api/clusterops/access/roles', roleDefinitions),
      http.post('*/api/clusterops/actions/preview', async ({ request }) => {
        const body = (await request.json()) as { action: ClusterAction };
        sent = body.action;
        return HttpResponse.json(plan(body.action, 'Give a role to diya'));
      }),
    );
    const { user } = renderStudio({ plugins, nav, path: '/clusterops/access' });

    await user.click(await screen.findByRole('button', { name: 'Review giving this role' }));
    expect(await screen.findByRole('form', { name: 'Give a role to diya' })).toBeInTheDocument();
    expect(sent).toEqual({ kind: 'assign_role', username: 'diya', role: 'inference_student' });
  });

  it('shows_sessions_with_connect_steps_and_reviews_a_restart', async () => {
    let sent: ClusterAction | undefined;
    server.use(
      serveApi('/api/clusterops/sessions', sessionList),
      serveApi('/api/clusterops/sessions/settings', sessionSettings),
      http.post('*/api/clusterops/actions/preview', async ({ request }) => {
        const body = (await request.json()) as { action: ClusterAction };
        sent = body.action;
        return HttpResponse.json(plan(body.action, 'Restart the session of diya'));
      }),
    );
    const { user } = renderStudio({ plugins, nav, path: '/clusterops/sessions' });

    const table = await screen.findByRole('table', { name: 'Fine-tuning sessions' });
    expect(within(table).getByText('1 (GPU share (48 GB))')).toBeInTheDocument();
    expect(await screen.findByText('Use your own password.')).toBeInTheDocument();

    await user.click(within(table).getByRole('button', { name: 'Restart' }));
    expect(await screen.findByRole('form', { name: 'Restart the session of diya' })).toBeInTheDocument();
    expect(sent).toEqual({ kind: 'restart_session', user: 'diya' });
  });

  it('sends_only_the_changed_session_settings', async () => {
    let sent: ClusterAction | undefined;
    server.use(
      serveApi('/api/clusterops/sessions', sessionList),
      serveApi('/api/clusterops/sessions/settings', sessionSettings),
      http.post('*/api/clusterops/actions/preview', async ({ request }) => {
        const body = (await request.json()) as { action: ClusterAction };
        sent = body.action;
        return HttpResponse.json(plan(body.action, 'Change the session settings'));
      }),
    );
    const { user } = renderStudio({ plugins, nav, path: '/clusterops/sessions' });

    const field = await screen.findByLabelText('batch_size');
    await user.clear(field);
    await user.type(field, '8');
    await user.click(screen.getByRole('button', { name: 'Review the new settings' }));

    expect(await screen.findByRole('form', { name: 'Change the session settings' })).toBeInTheDocument();
    expect(sent).toEqual({ kind: 'edit_session_settings', changes: { batch_size: '8' } });
  });

  it('explains_why_shared_storage_cannot_be_deleted_and_reviews_growing_a_home_folder', async () => {
    let sent: ClusterAction | undefined;
    server.use(
      serveApi('/api/clusterops/storage/volumes', storageList),
      http.post('*/api/clusterops/actions/preview', async ({ request }) => {
        const body = (await request.json()) as { action: ClusterAction };
        sent = body.action;
        return HttpResponse.json(plan(body.action, 'Make finetune-home-diya bigger'));
      }),
    );
    const { user } = renderStudio({ plugins, nav, path: '/clusterops/storage' });

    const table = await screen.findByRole('table', { name: 'Storage volumes' });
    expect(within(table).getByText('Every researcher needs the shared model files.')).toBeInTheDocument();
    expect(within(table).getAllByRole('button', { name: 'Delete' })).toHaveLength(1);
    expect(screen.getByText('worker-3: 800 GB free of 1000 GB')).toBeInTheDocument();

    await user.click(within(table).getByRole('button', { name: 'Make bigger' }));
    await user.type(screen.getByLabelText('New size in GB'), '80');
    await user.click(screen.getByRole('button', { name: 'Review' }));

    expect(await screen.findByRole('form', { name: 'Make finetune-home-diya bigger' })).toBeInTheDocument();
    expect(sent).toEqual({
      kind: 'expand_volume',
      namespace: 'reva-finetune',
      volume: 'finetune-home-diya',
      size_gib: 80,
    });
  });
});
