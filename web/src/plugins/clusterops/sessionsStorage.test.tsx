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

type SessionList = components['schemas']['ClusterSessionList'];
type SessionSettings = components['schemas']['ClusterSessionSettings'];
type StorageList = components['schemas']['ClusterStorageList'];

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

describe('cluster console sessions and storage', () => {
  it('shows_how_many_aidaptiv_sessions_are_free_and_who_holds_each_offload_drive', async () => {
    server.use(
      serveApi('/api/clusterops/sessions', sessionList),
      serveApi('/api/clusterops/sessions/settings', sessionSettings),
    );
    renderStudio({ plugins, nav, path: '/clusterops/sessions' });

    const capacity = await screen.findByRole('region', { name: 'aiDAPTIV capacity' });
    expect(await within(capacity).findByText('3 free')).toBeInTheDocument();
    expect(within(capacity).getByRole('meter', { name: 'aiDAPTIV sessions in use' })).toHaveAttribute('value', '1');
    expect(within(capacity).getByText('Other work').nextElementSibling).toHaveTextContent('1');
    const holders = within(capacity).getByRole('table', { name: 'Who holds each offload drive' });
    expect(within(holders).getByText('ravi')).toBeInTheDocument();
    expect(within(holders).getAllByText('Free')).toHaveLength(3);
    const drives = within(capacity).getByRole('table', { name: 'Offload drive space' });
    expect(within(drives).getByText('412 GB of 1000 GB')).toBeInTheDocument();
    expect(within(drives).getByText('Not reported')).toBeInTheDocument();
    expect(within(capacity).getByRole('link', { name: 'Open the NVMe Offload dashboard in Grafana' })).toHaveAttribute(
      'href',
      'https://grafana.example.test/dashboards?query=NVMe%20Offload',
    );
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

    const list = await screen.findByRole('list', { name: 'Fine-tuning sessions' });
    expect(within(list).getByText('GPU share (48 GB): 1')).toBeInTheDocument();
    expect(await screen.findByText('Use your own password.')).toBeInTheDocument();

    await user.click(within(list).getByRole('button', { name: 'Restart' }));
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

    const list = await screen.findByRole('list', { name: 'Storage volumes' });
    expect(within(list).getByText('Every researcher needs the shared model files.')).toBeInTheDocument();
    expect(within(list).getAllByRole('button', { name: 'Delete' })).toHaveLength(1);
    expect(within(list).getByText('Cannot be deleted.')).toBeInTheDocument();
    const space = within(screen.getByRole('list', { name: 'Free space' })).getByRole('listitem');
    expect(space).toHaveTextContent('worker-3');
    expect(space).toHaveTextContent('800 GB free of 1000 GB');

    await user.click(within(list).getByRole('button', { name: 'Make bigger' }));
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
