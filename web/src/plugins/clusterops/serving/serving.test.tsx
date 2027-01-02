import { QueryClient } from '@tanstack/react-query';
import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { afterEach, describe, expect, it, vi } from 'vitest';
import type { ShellNav } from '../../../api/client';
import type { components } from '../../../api/schema';
import { serveApi } from '../../../mocks/handlers';
import { r0AdminNav } from '../../../mocks/navigation';
import { server } from '../../../mocks/server';
import { renderStudio } from '../../../test/renderStudio';
import { plugins } from '../..';
import type { ClusterAction, ClusterPlan, ClusterServingChange } from '../api';

type Schemas = components['schemas'];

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

const serving: Schemas['ClusterServing'] = {
  namespace: 'reva-inference',
  checks: [{ label: 'The model serving add-on is installed', ok: true, detail: 'The cluster knows the engine type.' }],
  tiers: [
    {
      name: 'student',
      people: 'Students',
      parts: [
        { role: 'Router', name: 'student-router', ready: 1, wanted: 1 },
        { role: 'Cache server', name: 'student-cache', ready: 1, wanted: 1 },
        { role: 'Embedder', name: 'student-embed', ready: 1, wanted: 1 },
      ],
      engines: [
        {
          name: 'student-llm',
          model_url: '/data/models/qwen2.5-7b',
          served_name: 'qwen2.5-7b',
          running: true,
          ready: 1,
          tool_parser: 'hermes',
          gpu_memory_percent: 85,
          longest_request: null,
          embedding: false,
        },
      ],
    },
  ],
  changes: [],
};

const switchSteps = [
  'Stop the engine',
  'Restart the cache server to free GPU memory',
  'Give the engine its new settings',
  'Recreate the engine so it starts with them',
  'Restart the router so it finds the engines',
  'Check that the tier answers',
];

function change(state: ClusterServingChange['state'], done: number, note: string): ClusterServingChange {
  return {
    id: '0190c4a2-7777-7000-8000-000000000007',
    kind: 'switch_model',
    tier: 'student',
    engine: 'student-llm',
    reason: 'New term model',
    rolled_back: false,
    state,
    steps: switchSteps.map((title, index) => ({
      title,
      state: index < done ? 'done' : index === done ? (state === 'stopped' ? 'stopped' : 'current') : 'to_do',
    })),
    note,
    waiting: false,
    started_by: lakshmi,
    started_at: '2026-12-02T10:00:00Z',
    last_by: lakshmi,
    last_at: '2026-12-02T10:01:00Z',
  };
}

afterEach(() => {
  vi.useRealTimers();
  vi.restoreAllMocks();
});

describe('model serving', () => {
  it('reviews_a_model_switch_with_its_outage_and_every_step', async () => {
    let previewed: ClusterAction | undefined;
    server.use(
      serveApi('/api/clusterops/serving', serving),
      http.post('*/api/clusterops/actions/preview', async ({ request }) => {
        previewed = ((await request.json()) as { action: ClusterAction }).action;
        const plan: ClusterPlan = {
          action: previewed,
          risk: 'high',
          summary: 'Switch student-llm to llama-3.1-8b',
          impact: ['Students cannot chat for about 2-10 minutes while the engine reloads.'],
          before: {},
          after: {},
          fingerprint: 'f1',
          confirm_by_typing: 'student-llm',
          dry_run_only: false,
          steps: switchSteps,
        };
        return HttpResponse.json(plan);
      }),
    );
    const { user } = renderStudio({ plugins, nav, path: '/clusterops/serving' });

    const engines = await screen.findByRole('list', { name: 'Engines of the student tier' });
    expect(within(engines).getByText('qwen2.5-7b')).toBeInTheDocument();
    await user.click(within(engines).getByRole('button', { name: 'Switch model' }));
    const form = screen.getByRole('form', { name: 'Switch the model of student-llm' });
    await user.type(within(form).getByLabelText('Model folder or Hugging Face name'), '/data/models/llama-3.1-8b');
    await user.type(within(form).getByLabelText('Name people see'), 'llama-3.1-8b');
    await user.selectOptions(within(form).getByLabelText('Tool calling'), '');
    await user.click(within(form).getByRole('button', { name: 'Review model switch' }));

    expect(await screen.findByText(/Students cannot chat for about 2-10 minutes/)).toBeInTheDocument();
    const steps = screen.getByRole('list', { name: 'Steps this change runs' });
    expect(within(steps).getAllByRole('listitem').map((item) => item.textContent)).toEqual(switchSteps);
    expect(previewed).toEqual({
      kind: 'switch_model',
      model: {
        engine: 'student-llm',
        model_url: '/data/models/llama-3.1-8b',
        served_name: 'llama-3.1-8b',
        gpu_memory_percent: 85,
        longest_request: null,
        tool_parser: null,
        chat_template: null,
        embedding: false,
      },
    });
  });

  it('shows_where_a_switch_stopped_and_continues_it_then_refreshes_the_model_lists', async () => {
    const invalidate = vi.spyOn(QueryClient.prototype, 'invalidateQueries');
    let moved: unknown;
    server.use(
      serveApi('/api/clusterops/serving', {
        ...serving,
        changes: [
          change(
            'stopped',
            3,
            'Stopped at step 4 of 6 (Recreate the engine so it starts with them): etcd timed out. Press Continue to try step 4 again once the cause is fixed, or Roll back to put the previous model back.',
          ),
        ],
      }),
      http.post('*/api/clusterops/serving/changes/:id', async ({ request }) => {
        moved = await request.json();
        return HttpResponse.json(change('finished', 6, 'Finished. student-llm now serves llama-3.1-8b.'));
      }),
    );
    const { user } = renderStudio({ plugins, nav, path: '/clusterops/serving' });

    expect(await screen.findByText(/Stopped at step 4 of 6/)).toBeInTheDocument();
    expect(screen.getByText(/4\. Recreate the engine so it starts with them \(stopped here\)/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Roll back' })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Continue' }));

    expect(await screen.findByText('Finished. student-llm now serves llama-3.1-8b.')).toBeInTheDocument();
    expect(moved).toEqual({ step: 'continue' });
    for (const queryKey of [
      ['chat', 'models'],
      ['admin', 'models'],
      ['gateway', 'models'],
      ['gateway', 'playground-models'],
    ]) {
      expect(invalidate).toHaveBeenCalledWith({ queryKey });
    }
  });

  it('opens_the_add_engine_form_filled_in_from_an_approved_researcher_model', async () => {
    server.use(serveApi('/api/clusterops/serving', serving));
    renderStudio({
      plugins,
      nav,
      path: '/clusterops/serving?add=student&engine=qwen-tutor&model_url=%2Fdata%2Fmodels%2Fqwen-tutor&served_name=qwen-tutor',
    });

    const form = await screen.findByRole('form', { name: 'Add an engine to the student tier' });
    expect(within(form).getByLabelText(/^Engine name/)).toHaveValue('qwen-tutor');
    expect(within(form).getByLabelText(/^Model folder or Hugging Face name/)).toHaveValue('/data/models/qwen-tutor');
    expect(within(form).getByLabelText(/^Name people see/)).toHaveValue('qwen-tutor');
  });

  it('fills_in_a_model_switch_from_an_approved_model_to_replace_the_current_one', async () => {
    server.use(serveApi('/api/clusterops/serving', serving));
    const { user } = renderStudio({
      plugins,
      nav,
      path: '/clusterops/serving?add=student&engine=qwen-tutor&model_url=%2Fdata%2Fmodels%2Fqwen-tutor&served_name=qwen-tutor',
    });

    const add = await screen.findByRole('form', { name: 'Add an engine to the student tier' });
    expect(within(add).getByText(/press Switch model on one of the student engines/)).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Switch model' }));

    const form = await screen.findByRole('form', { name: 'Switch the model of student-llm' });
    expect(within(form).getByLabelText(/^Model folder or Hugging Face name/)).toHaveValue('/data/models/qwen-tutor');
    expect(within(form).getByLabelText(/^Name people see/)).toHaveValue('qwen-tutor');
  });

  it('lists_model_folders_and_offers_to_delete_only_unused_ones', async () => {
    server.use(
      serveApi('/api/clusterops/models', {
        data_dir: '/mnt/reva-data',
        servers: [
          {
            server: 'worker-2',
            tier: 'student',
            scan: {
              at: '2026-11-30T09:00:00Z',
              state: 'done',
              folders: [
                {
                  kind: 'model',
                  name: 'qwen2.5-7b',
                  size_kb: 15_000_000,
                  tool_template: true,
                  used_by: ['student-llm'],
                  check: null,
                },
                { kind: 'model', name: 'phi-3', size_kb: 2_097_152, tool_template: false, used_by: [], check: null },
              ],
            },
          },
        ],
        transfers: [],
        uploads_enabled: true,
        hugging_face_token: false,
        gpu_memory_gib: 96,
      }),
      serveApi('/api/clusterops/models/uploads', { enabled: true, largest_bytes: 0, uploads: [] }),
    );
    renderStudio({ plugins, nav, path: '/clusterops/models' });

    const folders = await screen.findByRole('list', { name: /Last checked/ });
    expect(within(folders).getByText('student-llm')).toBeInTheDocument();
    expect(within(folders).getByText('2.0 GB')).toBeInTheDocument();
    expect(within(folders).getByRole('button', { name: 'Delete phi-3' })).toBeInTheDocument();
    expect(within(folders).queryByRole('button', { name: 'Delete qwen2.5-7b' })).toBeNull();
    expect(screen.getByRole('form', { name: 'Download from Hugging Face' })).toBeInTheDocument();
  });

  it('runs_the_next_step_by_itself_while_a_change_is_in_progress', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    const moves: unknown[] = [];
    server.use(
      serveApi('/api/clusterops/serving', {
        ...serving,
        changes: [change('running', 1, 'Step 2 of 6: Restart the cache server to free GPU memory.')],
      }),
      http.post('*/api/clusterops/serving/changes/:id', async ({ request }) => {
        moves.push(await request.json());
        return HttpResponse.json(change('running', 2, 'Step 3 of 6: Give the engine its new settings.'));
      }),
    );
    renderStudio({ plugins, nav, path: '/clusterops/serving' });

    expect(await screen.findByText('Step 2 of 6: Restart the cache server to free GPU memory.')).toBeInTheDocument();
    expect(moves).toEqual([]);
    await vi.advanceTimersByTimeAsync(10_000);

    expect(await screen.findByText('Step 3 of 6: Give the engine its new settings.')).toBeInTheDocument();
    expect(moves).toEqual([{ step: 'continue' }]);
  });
});
