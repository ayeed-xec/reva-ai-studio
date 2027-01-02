import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it } from 'vitest';
import type { ShellNav } from '../../api/client';
import { serveApi } from '../../mocks/handlers';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import type { ModelDetail, ModelList } from './api';

const modelId = '0193a1c4-5b6e-7c00-8d00-000000000e01';
const bookingId = '0193a1c4-5b6e-7c00-8d00-000000000e02';
const engineId = '0193a1c4-5b6e-7c00-8d00-000000000e03';
const GIB = 1024 ** 3;

const nav: ShellNav = {
  person: { display_name: 'Dr Meera Rao', roles: ['Researcher'] },
  sections: [{ title: 'Compute', entries: [{ plugin: 'models', path: '/my-models', label: 'My models' }] }],
};

function researcher() {
  return serveApi('/api/auth/me', {
    id: '0190c4a2-3333-7000-8000-000000000004',
    display_name: 'Dr Meera Rao',
    roles: ['Researcher'],
    permissions: ['models.own'],
    everywhere: ['models.own'],
    labs: [],
    batches: [],
  });
}

function administrator() {
  const rights = ['models.own', 'models.review', 'clusterops.write'];
  return serveApi('/api/auth/me', {
    id: '0190c4a2-3333-7000-8000-000000000005',
    display_name: 'Lakshmi Anand',
    roles: ['Admin'],
    permissions: rights,
    everywhere: rights,
    labs: [],
    batches: [],
  });
}

const booking = {
  id: bookingId,
  slice: 'R2',
  memory_gib: 40,
  starts_at: '2026-12-04T09:00:00Z',
  ends_at: '2026-12-04T17:00:00Z',
};

const model: ModelDetail = {
  id: modelId,
  name: 'qwen-tutor',
  served_name: 'private/qwen-tutor',
  source: 'hugging_face',
  repository: 'Qwen/Qwen2.5-1.5B-Instruct',
  state: 'ready',
  problem: null,
  bytes: 3 * GIB,
  gpu_gib: 5,
  engine: null,
  request: null,
  created_at: '2026-12-04T08:00:00Z',
  revision: null,
  architecture: 'Qwen2ForCausalLM',
  checks: [{ label: 'Architecture', ok: true, detail: 'Qwen2ForCausalLM is supported.' }],
  files: [{ path: 'config.json', bytes: 700, received: 700 }],
  requests: [],
  events: [{ action: 'added', detail: 'Added from Hugging Face.', by_owner: true, at: '2026-12-04T08:00:00Z' }],
};

function list(overrides: Partial<ModelList> = {}): ModelList {
  return {
    models: [model],
    storage: { used: 3 * GIB, quota: 200 * GIB, largest: 60 * GIB },
    has_token: false,
    bookings: [booking],
    student_publishing: false,
    endpoint: '/api/gateway/v1',
    ...overrides,
  };
}

describe('my models', () => {
  it('lists_models_and_starts_a_download_from_hugging_face', async () => {
    let sent: unknown;
    server.use(
      researcher(),
      serveApi('/api/models/models', list()),
      http.post('*/api/models/models', async ({ request }) => {
        sent = await request.json();
        return HttpResponse.json({ id: modelId }, { status: 201 });
      }),
      serveApi(`/api/models/models/${modelId}`, model),
    );
    const { user } = renderStudio({ plugins, nav, path: '/my-models' });

    const table = await screen.findByRole('table', { name: 'Your models' });
    expect(within(table).getByRole('link', { name: 'qwen-tutor' })).toBeInTheDocument();
    expect(table).toHaveTextContent('private/qwen-tutor');
    const form = screen.getByRole('form', { name: 'Add a model' });
    await user.type(within(form).getByLabelText(/^Name/), 'llama-small');
    await user.type(within(form).getByLabelText(/^Hugging Face model/), 'meta-llama/Llama-3.2-1B');
    await user.click(within(form).getByRole('button', { name: 'Download' }));

    expect(await screen.findByRole('heading', { name: 'qwen-tutor', level: 1 })).toBeInTheDocument();
    expect(sent).toEqual({ name: 'llama-small', source: 'hugging_face', repository: 'meta-llama/Llama-3.2-1B' });
  });

  it('starts_the_model_on_a_booking_of_the_researcher', async () => {
    let started: unknown;
    server.use(
      researcher(),
      serveApi('/api/models/models', list()),
      serveApi(`/api/models/models/${modelId}`, model),
      http.post(`*/api/models/models/${modelId}/engine`, async ({ request }) => {
        started = await request.json();
        return HttpResponse.json({ id: engineId }, { status: 201 });
      }),
    );
    const { user } = renderStudio({ plugins, nav, path: `/my-models/${modelId}` });

    const form = await screen.findByRole('form', { name: 'Start the model' });
    await user.click(within(form).getByRole('button', { name: 'Start on my booking' }));

    expect(await screen.findByText(/The model is starting/)).toBeInTheDocument();
    expect(started).toEqual({ booking: bookingId });
  });

  it('asks_before_deleting_a_model_and_deletes_only_on_confirm', async () => {
    let deleted = 0;
    server.use(
      researcher(),
      serveApi('/api/models/models', list()),
      serveApi(`/api/models/models/${modelId}`, model),
      http.delete(`*/api/models/models/${modelId}`, () => {
        deleted += 1;
        return new HttpResponse(null, { status: 204 });
      }),
    );
    const { user, router } = renderStudio({ plugins, nav, path: `/my-models/${modelId}` });

    await user.click(await screen.findByRole('button', { name: 'Delete' }));
    let dialog = await screen.findByRole('dialog', { name: 'Delete qwen-tutor?' });
    await user.keyboard('{Escape}');
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(deleted).toBe(0);

    await user.click(screen.getByRole('button', { name: 'Delete' }));
    dialog = await screen.findByRole('dialog', { name: 'Delete qwen-tutor?' });
    await user.click(within(dialog).getByRole('button', { name: 'Delete' }));
    await waitFor(() => {
      expect(router.state.location.pathname).toBe('/my-models');
    });
    expect(deleted).toBe(1);
  });

  it('asks_the_running_private_model_through_the_gateway', async () => {
    let asked: unknown;
    const running: ModelDetail = {
      ...model,
      engine: {
        id: engineId,
        model_id: modelId,
        booking_id: bookingId,
        slice: 'R2',
        state: 'running',
        problem: null,
        served_name: 'private/qwen-tutor',
        started_at: '2026-12-04T09:05:00Z',
        ends_at: '2026-12-04T17:00:00Z',
      },
    };
    server.use(
      researcher(),
      serveApi('/api/models/models', list()),
      serveApi(`/api/models/models/${modelId}`, running),
      http.post('*/api/gateway/v1/chat/completions', async ({ request }) => {
        asked = await request.json();
        return HttpResponse.json({ choices: [{ message: { role: 'assistant', content: 'Hello from your model.' } }] });
      }),
    );
    const { user } = renderStudio({ plugins, nav, path: `/my-models/${modelId}` });

    const form = await screen.findByRole('form', { name: 'Try the model' });
    await user.type(within(form).getByLabelText('Ask your model'), 'Say hello');
    await user.click(within(form).getByRole('button', { name: 'Send' }));

    expect(await screen.findByText('Hello from your model.')).toBeInTheDocument();
    expect(asked).toMatchObject({ model: 'private/qwen-tutor', messages: [{ role: 'user', content: 'Say hello' }] });
    expect(screen.getByText(/Only you can call it/)).toBeInTheDocument();
  });

  it('sends_a_person_without_a_booking_to_book_a_gpu', async () => {
    const withBooking: ShellNav = {
      ...nav,
      sections: [...nav.sections, { title: 'GPU', entries: [{ plugin: 'booking', path: '/research', label: 'Book' }] }],
    };
    server.use(
      researcher(),
      serveApi('/api/models/models', list({ bookings: [] })),
      serveApi(`/api/models/models/${modelId}`, model),
    );
    renderStudio({ plugins, nav: withBooking, path: `/my-models/${modelId}` });

    expect(await screen.findByText(/You can run it during one of your GPU bookings/)).toBeInTheDocument();
    expect(within(screen.getByRole('main')).getByRole('link', { name: 'Book a GPU' })).toHaveAttribute('href', '/research');
  });

  it('opens_the_model_page_to_carry_on_when_an_upload_breaks', async () => {
    const half: ModelDetail = {
      ...model,
      source: 'upload',
      repository: null,
      state: 'uploading',
      files: [{ path: 'config.json', bytes: 2, received: 0 }],
    };
    server.use(
      researcher(),
      serveApi('/api/models/models', list()),
      serveApi(`/api/models/models/${modelId}`, half),
      http.post('*/api/models/models', () => HttpResponse.json({ id: modelId }, { status: 201 })),
      http.put(`*/api/models/models/${modelId}/files/:name`, () =>
        HttpResponse.json({ code: 'no_space', message: 'Your model storage is full.' }, { status: 422 }),
      ),
    );
    const { user, router } = renderStudio({ plugins, nav, path: '/my-models' });

    await user.click(await screen.findByRole('radio', { name: 'My computer' }));
    await user.type(screen.getByLabelText('Name'), 'qwen-tutor');
    const file = Object.assign(new File(['{}'], 'config.json'), { webkitRelativePath: '' });
    await user.upload(screen.getByLabelText('Model files'), file);
    await user.click(screen.getByRole('button', { name: 'Upload' }));

    expect(await screen.findByRole('heading', { name: 'Finish the upload' })).toBeInTheDocument();
    expect(screen.getByText(/1 file is not complete/)).toBeInTheDocument();
    expect(router.state.location.pathname).toBe(`/my-models/${modelId}`);
  });

  it('offers_students_as_an_audience_only_when_the_policy_allows_it', async () => {
    server.use(
      researcher(),
      serveApi('/api/models/models', list()),
      serveApi(`/api/models/models/${modelId}`, model),
    );
    renderStudio({ plugins, nav, path: `/my-models/${modelId}` });

    const form = await screen.findByRole('form', { name: 'Ask to share the model' });
    const audience = within(form).getByLabelText('Who may use it');
    expect(within(audience).getByRole('option', { name: 'Researchers' })).toBeInTheDocument();
    expect(within(audience).queryByRole('option', { name: 'Researchers and students' })).not.toBeInTheDocument();
  });

  it('sends_the_model_card_to_the_administrators', async () => {
    let card: unknown;
    server.use(
      researcher(),
      serveApi('/api/models/models', list({ student_publishing: true })),
      serveApi(`/api/models/models/${modelId}`, model),
      http.post(`*/api/models/models/${modelId}/requests`, async ({ request }) => {
        card = await request.json();
        return HttpResponse.json({ id: engineId }, { status: 201 });
      }),
    );
    const { user } = renderStudio({ plugins, nav, path: `/my-models/${modelId}` });

    const form = await screen.findByRole('form', { name: 'Ask to share the model' });
    await user.type(within(form).getByLabelText(/^Licence/), 'Apache-2.0');
    await user.type(within(form).getByLabelText(/^Source/), 'Qwen 2.5 instruct, tuned on our tutoring notes');
    await user.type(within(form).getByLabelText(/^Why others need it/), 'The data science course uses it');
    await user.selectOptions(within(form).getByLabelText('Who may use it'), 'everyone');
    await user.click(within(form).getByRole('button', { name: 'Send the request' }));

    expect(await screen.findByText(/sent to the administrators/)).toBeInTheDocument();
    expect(card).toEqual({
      name: 'qwen-tutor',
      licence: 'Apache-2.0',
      source: 'Qwen 2.5 instruct, tuned on our tutoring notes',
      reason: 'The data science course uses it',
      audience: 'everyone',
    });
  });

  it('offers_to_serve_a_copied_model_on_its_tier_and_warns_when_it_will_not_fit', async () => {
    const copied: ModelDetail = {
      ...model,
      gpu_gib: 120,
      request: {
        id: engineId,
        model_id: modelId,
        owner_id: '0190c4a2-3333-7000-8000-000000000005',
        name: 'Qwen Tutor',
        served_name: 'qwen-tutor',
        source: 'Qwen 2.5 instruct',
        licence: 'Apache-2.0',
        audience: 'researchers',
        reason: 'Research groups compare against it',
        state: 'approved',
        tier: 'researcher',
        note: null,
        problem: null,
        serve: { tier: 'researcher', model_url: '/data/models/qwen-tutor', served_name: 'qwen-tutor' },
        tier_gpu_gib: 96,
        created_at: '2026-12-04T08:30:00Z',
        decided_at: '2026-12-04T08:31:00Z',
      },
    };
    server.use(
      administrator(),
      serveApi('/api/models/models', list()),
      serveApi(`/api/models/models/${modelId}`, copied),
    );
    renderStudio({ plugins, nav, path: `/my-models/${modelId}` });

    const serve = await screen.findByRole('link', { name: 'Serve it on the researcher tier' });
    expect(serve).toHaveAttribute(
      'href',
      '/clusterops/serving?add=researcher&engine=qwen-tutor&model_url=%2Fdata%2Fmodels%2Fqwen-tutor&served_name=qwen-tutor',
    );
    expect(screen.getByRole('alert')).toHaveTextContent('an engine on the researcher tier has 96 GB');
  });
});
