import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it } from 'vitest';
import type { ShellNav } from '../../../api/client';
import type { components } from '../../../api/schema';
import { serveApi } from '../../../mocks/handlers';
import { r0AdminNav } from '../../../mocks/navigation';
import { server } from '../../../mocks/server';
import { renderStudio } from '../../../test/renderStudio';
import { plugins } from '../..';
import type { ClusterAction, ClusterModelCheck, ClusterModelFiles, ClusterPlan, ClusterUpload } from '../api';

const nav: ShellNav = {
  ...r0AdminNav,
  sections: r0AdminNav.sections.map((section) =>
    section.title === 'Administration'
      ? {
          ...section,
          entries: [
            ...section.entries,
            {
              plugin: 'clusterops',
              path: '/clusterops',
              label: 'Cluster console',
            },
          ],
        }
      : section,
  ),
};

const lakshmi = {
  id: '0190c4a2-1111-7000-8000-000000000001',
  display_name: 'Lakshmi Anand',
};

const embeddingCheck: ClusterModelCheck = {
  ready: true,
  problems: [],
  warnings: [],
  architecture: 'XLMRobertaModel',
  embedding: true,
  parameters: 568_000_000,
  dtype: 'float32',
  size_bytes: 2_270_000_000,
  weights_bytes: 2_272_000_000,
  needs_gpu_bytes: 4_874_000_000,
};

function files(folders: ClusterModelFiles['servers'][number]['scan'] = null): ClusterModelFiles {
  return {
    data_dir: '/mnt/reva-data',
    servers: [{ server: 'worker-2', tier: 'student', scan: folders }],
    transfers: [],
    uploads_enabled: true,
    hugging_face_token: true,
    gpu_memory_gib: 96,
  };
}

const serving: components['schemas']['ClusterServing'] = {
  namespace: 'reva-inference',
  checks: [],
  tiers: [
    {
      name: 'student',
      people: 'Students',
      parts: [],
      engines: [
        {
          name: 'student-embed',
          model_url: '/data/models/bge-small',
          served_name: 'bge-small',
          running: true,
          ready: 1,
          tool_parser: null,
          gpu_memory_percent: 20,
          longest_request: null,
          embedding: true,
        },
      ],
    },
  ],
  changes: [],
};

function previewing(seen: ClusterAction[]) {
  return http.post('*/api/clusterops/actions/preview', async ({ request }) => {
    const action = ((await request.json()) as { action: ClusterAction }).action;
    seen.push(action);
    const plan: ClusterPlan = {
      action,
      risk: 'normal',
      summary: `Review ${action.kind}`,
      impact: ['A helper starts on worker-2.'],
      before: {},
      after: {},
      fingerprint: 'f1',
      confirm_by_typing: null,
      dry_run_only: true,
      steps: [],
    };
    return HttpResponse.json(plan);
  });
}

function picked(path: string, content: string) {
  const file = new File([content], path.split('/').pop() ?? path);
  Object.defineProperty(file, 'webkitRelativePath', { value: path });
  return file;
}

function applying(outcome: 'done' | 'dry_run') {
  return http.post('*/api/clusterops/actions/apply', () =>
    HttpResponse.json({
      id: '0190c4a2-9999-7000-8000-000000000009',
      by: lakshmi,
      kind: 'download_model',
      target: 'worker-2',
      reason: 'New model',
      risk: 'normal',
      outcome,
      detail: outcome === 'dry_run' ? 'Checked only: nothing was sent to the cluster.' : 'The download started.',
      before: {},
      after: {},
      at: '2026-12-03T09:00:00Z',
    }),
  );
}

async function downloadThroughTheWizard(outcome: 'done' | 'dry_run') {
  const seen: ClusterAction[] = [];
  server.use(
    serveApi('/api/clusterops/areas', {
      dry_run_only: outcome === 'dry_run',
      areas: [],
    }),
    serveApi('/api/clusterops/models', files()),
    serveApi('/api/clusterops/models/uploads', {
      enabled: true,
      largest_bytes: 0,
      uploads: [],
    }),
    previewing(seen),
    applying(outcome),
  );
  const { user } = renderStudio({
    plugins,
    nav,
    path: '/clusterops/models/add?tier=student',
  });
  await user.type(await screen.findByLabelText('Hugging Face name'), 'Qwen/Qwen2.5-7B-Instruct');
  await user.type(screen.getByLabelText('Folder name'), 'qwen2.5-7b');
  expect(screen.queryByRole('button', { name: /Next/ })).not.toBeInTheDocument();
  await user.click(screen.getByRole('button', { name: 'Review download' }));
  expect(await screen.findByText('Review download_model')).toBeInTheDocument();
  expect(screen.getByText(/Practice mode: none of this will happen/)).toBeInTheDocument();
  expect(screen.queryByRole('button', { name: 'Next: wait for the files' })).not.toBeInTheDocument();
  await user.type(screen.getByLabelText(/Why are you making this change/), 'New model');
  await user.click(screen.getByRole('button', { name: 'Check this change' }));
  expect(seen[0]).toEqual({
    kind: 'download_model',
    server: 'worker-2',
    repository: 'Qwen/Qwen2.5-7B-Instruct',
    folder: 'qwen2.5-7b',
    dataset: false,
    token_secret: null,
  });
}

describe('adding a model', () => {
  it('offers_no_next_step_until_a_download_is_sent_and_says_practice_mode_sent_nothing', async () => {
    await downloadThroughTheWizard('dry_run');

    expect((await screen.findAllByText(/Nothing was sent. Turn off practice mode/)).length).toBeGreaterThan(0);
    expect(screen.queryByRole('button', { name: 'Next: wait for the files' })).not.toBeInTheDocument();
  });

  it('moves_on_to_the_files_once_a_download_is_sent', async () => {
    await downloadThroughTheWizard('done');

    expect(await screen.findByRole('button', { name: 'Next: wait for the files' })).toBeInTheDocument();
  });

  it('says_the_folder_log_is_not_readable_instead_of_saying_there_are_no_folders', async () => {
    server.use(
      serveApi('/api/clusterops/models', files({ at: '2026-12-03T09:00:00Z', state: 'unreadable', folders: [] })),
      serveApi('/api/clusterops/models/uploads', { enabled: true, largest_bytes: 0, uploads: [] }),
    );
    renderStudio({ plugins, nav, path: '/clusterops/models' });

    expect(await screen.findByText(/Log not readable \(permission\)/)).toBeInTheDocument();
    expect(screen.getByText(/may not read its log \(pods\/log\)/)).toBeInTheDocument();
    expect(screen.queryByText(/No model or dataset folders were found/)).not.toBeInTheDocument();
  });

  it('shows_transfers_checks_and_embedding_models_on_the_model_files_page', async () => {
    server.use(
      serveApi('/api/clusterops/models', {
        ...files({
          at: '2026-12-03T09:00:00Z',
          state: 'done',
          folders: [
            {
              kind: 'model',
              name: 'bge-m3',
              size_kb: 2_200_000,
              tool_template: false,
              used_by: [],
              check: embeddingCheck,
            },
          ],
        }),
        transfers: [
          {
            job: 'model-download-1796115600',
            kind: 'download',
            server: 'worker-2',
            folder: 'llama-3.1-8b',
            state: 'running',
            started_at: '2026-12-03T09:10:00Z',
            progress_kb: 5_000_000,
            note: null,
          },
        ],
      }),
      serveApi('/api/clusterops/models/uploads', {
        enabled: true,
        largest_bytes: 0,
        uploads: [],
      }),
    );
    renderStudio({ plugins, nav, path: '/clusterops/models' });

    const transfers = await screen.findByRole('table', {
      name: /Recent downloads and copies/,
    });
    expect(within(transfers).getByText('llama-3.1-8b')).toBeInTheDocument();
    expect(within(transfers).getByText('In progress')).toBeInTheDocument();
    const folders = screen.getByRole('table', { name: /Last checked/ });
    expect(within(folders).getByText('Embedding')).toBeInTheDocument();
    expect(within(folders).getByText('Can be served')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Add a model' })).toHaveAttribute('href', '/clusterops/models/add');
  });

  it('uploads_a_folder_in_parts_resumes_where_the_studio_stands_and_offers_the_copy', async () => {
    const sizes: Record<string, number> = {
      'config.json': 26,
      'model.safetensors': 12,
      'tokenizer.json': 2,
    };
    const received: Record<string, number> = {
      'config.json': 0,
      'model.safetensors': 0,
      'tokenizer.json': 0,
    };
    const parts: string[] = [];
    let started = false;
    let refusedOnce = false;
    const seen: ClusterAction[] = [];
    function upload(): ClusterUpload {
      const total = Object.values(sizes).reduce((sum, size) => sum + size, 0);
      const arrived = Object.values(received).reduce((sum, size) => sum + size, 0);
      return {
        id: '0190c4a2-8888-7000-8000-000000000008',
        folder: 'tiny-llama',
        total_bytes: total,
        received_bytes: arrived,
        complete: arrived === total,
        files: Object.entries(sizes).map(([path, bytes]) => ({
          path,
          bytes,
          received: received[path] ?? 0,
        })),
        check:
          arrived === total
            ? {
                ...embeddingCheck,
                embedding: false,
                architecture: 'LlamaForCausalLM',
              }
            : null,
        copies: [],
        by: lakshmi,
        at: '2026-12-03T09:00:00Z',
      };
    }
    server.use(
      serveApi('/api/clusterops/models', files()),
      http.get('*/api/clusterops/models/uploads', () =>
        HttpResponse.json({
          enabled: true,
          largest_bytes: 500,
          uploads: started ? [upload()] : [],
        }),
      ),
      http.post('*/api/clusterops/models/uploads', () => {
        started = true;
        return HttpResponse.json(upload(), { status: 201 });
      }),
      http.put('*/api/clusterops/models/uploads/:id/parts', async ({ request }) => {
        const query = new URL(request.url).searchParams;
        const path = query.get('path') ?? '';
        const offset = Number(query.get('offset'));
        const bytes = (await request.arrayBuffer()).byteLength;
        parts.push(`${path}@${String(offset)}+${String(bytes)}`);
        if (path === 'model.safetensors' && !refusedOnce) {
          refusedOnce = true;
          received[path] = 4;
          return HttpResponse.json(
            {
              code: 'upload_out_of_step',
              message: 'The studio has 4 bytes of model.safetensors.',
            },
            { status: 409 },
          );
        }
        received[path] = offset + bytes;
        return HttpResponse.json({ received: received[path] });
      }),
      previewing(seen),
    );
    const { user } = renderStudio({
      plugins,
      nav,
      path: '/clusterops/models/add?tier=student',
    });

    await user.click(await screen.findByRole('radio', { name: 'Upload from this computer' }));
    await user.upload(screen.getByLabelText('Model folder'), [
      picked('tiny-llama/config.json', '{"architectures":["Llama"]}'.slice(0, 26)),
      picked('tiny-llama/model.safetensors', '0123456789ab'),
      picked('tiny-llama/tokenizer.json', '{}'),
      picked('tiny-llama/.cache/lock', 'x'),
    ]);
    expect(screen.getByLabelText('Folder name on the servers')).toHaveValue('tiny-llama');
    await user.click(screen.getByRole('button', { name: 'Upload' }));

    expect(await screen.findByText('All 1 MB arrived.', {}, { timeout: 3000 })).toBeInTheDocument();
    expect(parts).toEqual([
      'config.json@0+26',
      'model.safetensors@0+12',
      'model.safetensors@4+8',
      'tokenizer.json@0+2',
    ]);
    const check = await screen.findByRole('region', { name: 'Model check' });
    expect(within(check).getByText('Can be served')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Review copy to the student tier' }));
    expect(await screen.findByText('Review copy_uploaded_model')).toBeInTheDocument();
    expect(seen).toEqual([
      {
        kind: 'copy_uploaded_model',
        upload: '0190c4a2-8888-7000-8000-000000000008',
        tier: 'student',
      },
    ]);
  });

  it('serves_an_embedding_model_by_switching_an_engine_with_the_folder_filled_in', async () => {
    const seen: ClusterAction[] = [];
    server.use(
      serveApi(
        '/api/clusterops/models',
        files({
          at: '2026-12-03T09:00:00Z',
          state: 'done',
          folders: [
            {
              kind: 'model',
              name: 'bge-m3',
              size_kb: 2_200_000,
              tool_template: false,
              used_by: [],
              check: embeddingCheck,
            },
          ],
        }),
      ),
      serveApi('/api/clusterops/serving', serving),
      previewing(seen),
    );
    const { user } = renderStudio({
      plugins,
      nav,
      path: '/clusterops/models/add?step=serve&tier=student&folder=bge-m3',
    });

    const form = await screen.findByRole('form', {
      name: 'Switch the model of student-embed',
    });
    expect(within(form).getByLabelText('Model folder or Hugging Face name')).toHaveValue('/data/models/bge-m3');
    expect(within(form).getByRole('checkbox', { name: /Embedding model/ })).toBeChecked();
    await user.click(within(form).getByRole('button', { name: 'Review model switch' }));

    expect(await screen.findByText('Review switch_model')).toBeInTheDocument();
    expect(seen[0]).toMatchObject({
      kind: 'switch_model',
      model: {
        engine: 'student-embed',
        model_url: '/data/models/bge-m3',
        served_name: 'bge-m3',
        embedding: true,
      },
    });
  });

  it('says_the_tier_serves_the_model_once_its_router_lists_it', async () => {
    server.use(
      serveApi('/api/clusterops/models', files()),
      serveApi('/api/clusterops/serving/answers/student', {
        tier: 'student',
        reached: true,
        models: ['/data/models/bge-m3'],
        message: 'The student router lists /data/models/bge-m3.',
      }),
    );
    renderStudio({
      plugins,
      nav,
      path: '/clusterops/models/add?step=check&tier=student&folder=bge-m3',
    });

    expect(await screen.findByText('Serving')).toBeInTheDocument();
    expect(
      screen.getByText(
        'bge-m3 is served on the student tier. People see it in chat and the model lists within a minute.',
      ),
    ).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Done' })).toHaveAttribute('href', '/clusterops/models');
  });
});
