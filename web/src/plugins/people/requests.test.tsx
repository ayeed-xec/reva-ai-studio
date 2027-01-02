import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it } from 'vitest';
import type { ShellNav } from '../../api/client';
import { serveApi } from '../../mocks/handlers';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import type { WindowRequest } from './api';

const windowId = '0193a1c4-5b6e-7c00-8d00-000000000332';

const adminNav: ShellNav = {
  person: { display_name: 'Lab Admin', roles: ['Admin'] },
  sections: [
    {
      title: 'Administration',
      entries: [
        { plugin: 'people', path: '/admin/requests', label: 'Requests' },
        { plugin: 'queue', path: '/admin/training-queue', label: 'Waiting training jobs' },
      ],
    },
  ],
};

function admin(permissions: string[]) {
  return serveApi('/api/auth/me', {
    id: '0190c4a2-3333-7000-8000-000000000009',
    display_name: 'Lab Admin',
    roles: ['Admin'],
    permissions,
    everywhere: permissions,
    labs: [],
    batches: [],
  });
}

const request: WindowRequest = {
  id: windowId,
  requester: 'Dr Meera Rao',
  starts_at: '2026-12-01T14:30:00Z',
  ends_at: '2026-12-02T02:30:00Z',
  gpu_shares: 4,
  reason: 'Pre-train a 7B model',
  state: 'requested',
  decided_at: null,
};

describe('requests (admin)', () => {
  it('shows_gpu_hours_and_whole_gpu_time_on_one_page_and_approves_a_window', async () => {
    let approved = false;
    server.use(
      admin(['people.approve_request', 'queue.approve_window']),
      serveApi('/api/people/grants/approvals', { requests: [] }),
      serveApi('/api/queue/window-requests', [request]),
      http.post(`*/api/queue/window-requests/${windowId}/approve`, () => {
        approved = true;
        return new HttpResponse(null, { status: 204 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: adminNav, path: '/admin/requests' });

    expect(await screen.findByRole('heading', { name: 'Approvals', level: 1 })).toBeInTheDocument();
    expect(await screen.findByText('Nothing waiting: GPU hours.')).toBeInTheDocument();
    const table = await screen.findByRole('list', { name: 'Whole-GPU time requests waiting for a decision' });
    expect(table).toHaveTextContent('Pre-train a 7B model');
    await user.click(within(table).getByRole('button', { name: "Approve Dr Meera Rao's window" }));

    expect(await screen.findByText(/Approved Dr Meera Rao's window/)).toBeInTheDocument();
    expect(approved).toBe(true);
  });

  it('says_when_no_whole_gpu_requests_are_waiting', async () => {
    server.use(
      admin(['people.approve_request', 'queue.approve_window']),
      serveApi('/api/people/grants/approvals', { requests: [] }),
      serveApi('/api/queue/window-requests', []),
    );
    renderStudio({ plugins, nav: adminNav, path: '/admin/requests' });

    expect(await screen.findByRole('heading', { name: 'Nothing is waiting for you' })).toBeInTheDocument();
    expect(screen.getByText('New requests appear here. Checked: GPU hours, whole-GPU time.')).toBeInTheDocument();
  });

  it('leaves_out_whole_gpu_time_without_the_right_to_decide_it', async () => {
    server.use(admin(['people.approve_request']), serveApi('/api/people/grants/approvals', { requests: [] }));
    renderStudio({ plugins, nav: adminNav, path: '/admin/requests' });

    expect(await screen.findByRole('heading', { name: 'Nothing is waiting for you' })).toBeInTheDocument();
    expect(screen.getByText('New requests appear here. Checked: GPU hours.')).toBeInTheDocument();
    expect(screen.queryByRole('heading', { name: 'Whole-GPU time' })).not.toBeInTheDocument();
  });

  it('leaves_out_whole_gpu_time_when_its_plugin_is_not_served', async () => {
    server.use(
      admin(['people.approve_request', 'queue.approve_window']),
      serveApi('/api/people/grants/approvals', { requests: [] }),
      http.get('*/api/queue/window-requests', () =>
        HttpResponse.json({ code: 'not_found', message: 'There is nothing at this address.' }, { status: 404 }),
      ),
    );
    renderStudio({ plugins, nav: adminNav, path: '/admin/requests' });

    expect(await screen.findByRole('heading', { name: 'Nothing is waiting for you' })).toBeInTheDocument();
    expect(screen.getByText('New requests appear here. Checked: GPU hours.')).toBeInTheDocument();
    await waitFor(() => {
      expect(screen.queryByRole('heading', { name: 'Whole-GPU time' })).not.toBeInTheDocument();
    });
    expect(screen.queryByText('The requests could not be loaded')).not.toBeInTheDocument();
  });

  it('asks_once_and_does_not_retry_a_section_that_is_not_served', async () => {
    let asked = 0;
    server.use(
      admin(['people.approve_request', 'queue.approve_window']),
      serveApi('/api/people/grants/approvals', { requests: [] }),
      http.get('*/api/queue/window-requests', () => {
        asked += 1;
        return HttpResponse.json({ code: 'not_found', message: 'There is nothing at this address.' }, { status: 404 });
      }),
    );
    renderStudio({ plugins, nav: adminNav, path: '/admin/requests' });

    expect(await screen.findByRole('heading', { name: 'Nothing is waiting for you' })).toBeInTheDocument();
    expect(screen.getByText('New requests appear here. Checked: GPU hours.')).toBeInTheDocument();
    await waitFor(() => {
      expect(asked).toBe(1);
    });
    await new Promise((resolve) => setTimeout(resolve, 300));
    expect(asked).toBe(1);
  });

  it('shows_the_error_state_when_a_section_fails_with_a_server_error', async () => {
    server.use(
      admin(['people.approve_request', 'queue.approve_window']),
      serveApi('/api/people/grants/approvals', { requests: [] }),
      http.get('*/api/queue/window-requests', () =>
        HttpResponse.json({ code: 'internal', message: 'Something broke.' }, { status: 500 }),
      ),
    );
    renderStudio({ plugins, nav: adminNav, path: '/admin/requests' });

    expect(await screen.findByRole('heading', { name: 'Whole-GPU time' })).toBeInTheDocument();
    expect(await screen.findByText('The requests could not be loaded', {}, { timeout: 8000 })).toBeInTheDocument();
    expect(screen.getByText('Nothing waiting: GPU hours.')).toBeInTheDocument();
    expect(screen.queryByRole('heading', { name: 'Nothing is waiting for you' })).not.toBeInTheDocument();
  }, 15000);

  it.each(['/admin/gpu-hours', '/admin/whole-gpu'])('sends_the_old_address_%s_to_requests', async (path) => {
    server.use(admin(['people.approve_request']), serveApi('/api/people/grants/approvals', { requests: [] }));
    const { router } = renderStudio({ plugins, nav: adminNav, path });

    expect(await screen.findByRole('heading', { name: 'Approvals', level: 1 })).toBeInTheDocument();
    expect(router.state.location.pathname).toBe('/admin/requests');
  });
});

describe('dataset storage requests (admin)', () => {
  it('approves_more_dataset_storage_from_the_requests_inbox', async () => {
    const storageId = '0193a1c4-5b6e-7c00-8d00-000000000d51';
    let approved: unknown;
    server.use(
      admin(['people.approve_request', 'datasets.oversee']),
      serveApi('/api/people/grants/approvals', { requests: [] }),
      serveApi('/api/datasets/requests', {
        requests: [
          {
            id: storageId,
            person: 'Diya Patel',
            requested_gib: 20,
            reason: 'Final-year project images',
            status: 'pending',
            granted_gib: null,
            note: null,
            used_bytes: 1932735283,
            limit_bytes: 2147483648,
            created_at: '2026-12-02T09:00:00Z',
            decided_at: null,
          },
        ],
      }),
      http.post(`*/api/datasets/requests/${storageId}/approve`, async ({ request: sent }) => {
        approved = await sent.json();
        return new HttpResponse(null, { status: 204 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: adminNav, path: '/admin/requests' });

    const table = await screen.findByRole('list', { name: 'Dataset storage requests waiting for a decision' });
    expect(table).toHaveTextContent('20 GB more');
    expect(table).toHaveTextContent('1.8 GB of 2.0 GB');
    await user.click(within(table).getByRole('button', { name: "Approve Diya Patel's storage request" }));

    expect(await screen.findByText('Diya Patel now has 20 GB more dataset storage.')).toBeInTheDocument();
    expect(approved).toEqual({});
  });

  it('leaves_storage_requests_out_for_someone_who_cannot_decide_them', async () => {
    server.use(admin(['people.approve_request']), serveApi('/api/people/grants/approvals', { requests: [] }));
    renderStudio({ plugins, nav: adminNav, path: '/admin/requests' });

    expect(await screen.findByText('New requests appear here. Checked: GPU hours.')).toBeInTheDocument();
    expect(screen.queryByRole('heading', { name: 'Dataset storage' })).not.toBeInTheDocument();
  });
});

describe('model sharing requests (admin)', () => {
  const requestId = '0193a1c4-5b6e-7c00-8d00-000000000e11';
  const card = {
    id: requestId,
    model_id: '0193a1c4-5b6e-7c00-8d00-000000000e01',
    owner_id: '0190c4a2-3333-7000-8000-000000000004',
    person: 'Dr Meera Rao',
    name: 'Qwen tutor',
    served_name: 'qwen-tutor',
    source: 'Qwen 2.5 instruct, tuned on tutoring notes',
    licence: 'Apache-2.0',
    audience: 'researchers',
    reason: 'The NLP group uses it',
    state: 'waiting',
    tier: 'researcher',
    note: null,
    problem: null,
    serve: null,
    tier_gpu_gib: null,
    created_at: '2026-12-04T08:00:00Z',
    decided_at: null,
    bytes: 3 * 1024 ** 3,
    architecture: 'Qwen2ForCausalLM',
    gpu_gib: 5,
    embedding: false,
    repository: 'Qwen/Qwen2.5-1.5B-Instruct',
  };

  it('leaves_out_model_requests_when_the_models_plugin_is_off', async () => {
    let asked = false;
    server.use(
      admin(['people.approve_request', 'models.review']),
      serveApi('/api/people/grants/approvals', { requests: [] }),
      http.get('*/api/models/requests', () => {
        asked = true;
        return HttpResponse.json({ code: 'not_found', message: 'Not found' }, { status: 404 });
      }),
    );
    renderStudio({ plugins, nav: adminNav, path: '/admin/requests' });

    await waitFor(() => {
      expect(asked).toBe(true);
    });
    await waitFor(() => {
      expect(screen.queryByText('Loading the requests')).not.toBeInTheDocument();
    });
    expect(screen.queryByRole('heading', { name: /Researchers.* own models/ })).not.toBeInTheDocument();
    expect(screen.queryByText('The requests could not be loaded')).not.toBeInTheDocument();
  });

  it('approves_a_model_and_declines_another_with_a_note', async () => {
    let approved = false;
    let declined: unknown;
    server.use(
      admin(['people.approve_request', 'models.review']),
      serveApi('/api/people/grants/approvals', { requests: [] }),
      serveApi('/api/models/requests', { requests: [card] }),
      http.post(`*/api/models/requests/${requestId}/approve`, () => {
        approved = true;
        return new HttpResponse(null, { status: 204 });
      }),
      http.post(`*/api/models/requests/${requestId}/decline`, async ({ request }) => {
        declined = await request.json();
        return new HttpResponse(null, { status: 204 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: adminNav, path: '/admin/requests' });

    const table = await screen.findByRole('list', { name: "Requests to share researchers' own models" });
    expect(table).toHaveTextContent('Dr Meera Rao');
    expect(table).toHaveTextContent('LicenceApache-2.0');
    await user.click(within(table).getByRole('button', { name: 'Approve Qwen tutor' }));
    expect(await screen.findByText(/Copying Qwen tutor/)).toBeInTheDocument();
    expect(approved).toBe(true);

    await user.click(within(table).getByRole('button', { name: 'Decline Qwen tutor' }));
    const dialog = screen.getByRole('dialog', { name: 'Decline Qwen tutor?' });
    await user.type(within(dialog).getByLabelText('Note'), 'Please add the licence file first.');
    await user.click(within(dialog).getByRole('button', { name: 'Decline' }));
    expect(await screen.findByText(/Declined Dr Meera Rao's model/)).toBeInTheDocument();
    expect(declined).toEqual({ note: 'Please add the licence file first.' });
  });

  it('links_an_approved_model_to_the_cluster_console_with_the_engine_filled_in', async () => {
    server.use(
      admin(['people.approve_request', 'models.review']),
      serveApi('/api/people/grants/approvals', { requests: [] }),
      serveApi('/api/models/requests', {
        requests: [
          {
            ...card,
            state: 'approved',
            serve: { tier: 'researcher', model_url: '/mnt/reva-data/models/qwen-tutor', served_name: 'qwen-tutor' },
          },
        ],
      }),
    );
    renderStudio({ plugins, nav: adminNav, path: '/admin/requests' });

    const link = await screen.findByRole('link', { name: 'Turn it on in the cluster console' });
    expect(link.getAttribute('href')).toBe(
      '/clusterops/serving?add=researcher&engine=qwen-tutor&model_url=%2Fmnt%2Freva-data%2Fmodels%2Fqwen-tutor&served_name=qwen-tutor',
    );
    expect(screen.getByRole('button', { name: 'Stop sharing Qwen tutor' })).toBeInTheDocument();
  });

  it('marks_an_embedding_model_and_warns_when_a_model_is_too_big_for_its_tier', async () => {
    server.use(
      admin(['people.approve_request', 'models.review']),
      serveApi('/api/people/grants/approvals', { requests: [] }),
      serveApi('/api/models/requests', {
        requests: [
          { ...card, architecture: 'BertModel', embedding: true, served_name: 'bge-small-embed' },
          { ...card, id: '0193a1c4-5b6e-7c00-8d00-000000000e12', name: 'Llama big', gpu_gib: 140, tier_gpu_gib: 96 },
        ],
      }),
    );
    renderStudio({ plugins, nav: adminNav, path: '/admin/requests' });

    const table = await screen.findByRole('list', { name: "Requests to share researchers' own models" });
    expect(table).toHaveTextContent('Embedding model: it turns text into vectors for search, not chat.');
    expect(table).toHaveTextContent('Too big for the researcher tier: an engine there has 96 GB of GPU memory.');
  });

  it('leaves_out_model_requests_without_the_right_to_review_them', async () => {
    server.use(admin(['people.approve_request']), serveApi('/api/people/grants/approvals', { requests: [] }));
    renderStudio({ plugins, nav: adminNav, path: '/admin/requests' });

    expect(await screen.findByRole('heading', { name: 'Nothing is waiting for you' })).toBeInTheDocument();
    expect(screen.getByText('New requests appear here. Checked: GPU hours.')).toBeInTheDocument();
    expect(screen.queryByRole('heading', { name: "Researchers' own models" })).not.toBeInTheDocument();
  });
});
