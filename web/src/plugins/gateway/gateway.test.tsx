import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it } from 'vitest';
import type { ShellNav } from '../../api/client';
import type { components } from '../../api/schema';
import { r0AdminNav, r0StudentNav } from '../../mocks/navigation';
import { users } from '../../mocks/r0';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';

type Schemas = components['schemas'];

const path = '/admin/gateway';

const adminNav: ShellNav = {
  ...r0AdminNav,
  sections: [
    ...r0AdminNav.sections,
    { title: 'Administration', entries: [{ plugin: 'gateway', path, label: 'Model gateway' }] },
  ],
};

const load = (in_flight: number, waiting: number, slots: number): Schemas['ClassLoad'] => ({ in_flight, waiting, slots });

const queue: Schemas['GatewayQueue'] = {
  capacity: 64,
  in_flight: 41,
  classes: {
    live_class: load(38, 0, 64),
    graded_work: load(0, 0, 48),
    tutor: load(0, 0, 16),
    playground: load(3, 5, 4),
  },
};

const settings: Schemas['GatewaySettings'] = {
  max_in_flight: 64,
  per_user_in_flight: 1,
  queue_budget_seconds: 20,
  slots: { live_class: 64, graded_work: 48, tutor: 16, playground: 4 },
  lab_caps: { prompt_tokens: 512, completion_tokens: 128 },
  playground_caps: { prompt_tokens: 512, completion_tokens: 128 },
};

const usage: Schemas['GatewayUsage'] = {
  since: '2026-12-01T09:00:00Z',
  classes: [
    {
      priority: 'live_class',
      requests: 1840,
      refused: 0,
      cut_short: 212,
      clamped: 97,
      prompt_tokens: 402_113,
      completion_tokens: 188_906,
      p95_queue_wait_ms: 0,
      p95_first_token_ms: 640,
    },
  ],
  chat: { requests: 60, refused: 2, cut_short: 3, prompt_tokens: 12_000, completion_tokens: 9_094 },
};

function serveGateway(people: Schemas['PersonalCaps'][] = []) {
  return [
    http.get('*/api/gateway/queue', () => HttpResponse.json(queue)),
    http.get('*/api/gateway/usage', () => HttpResponse.json(usage)),
    http.get('*/api/gateway/settings', () => HttpResponse.json(settings)),
    http.get('*/api/gateway/labs', () => HttpResponse.json({ labs: [] })),
    http.get('*/api/gateway/people', () => HttpResponse.json({ people })),
    http.get('*/api/chat/models', () =>
      HttpResponse.json({
        models: [
          { id: 'reva-student-chat', tier: 'student' },
          { id: 'reva-research-chat', tier: 'researcher' },
        ],
        embedding_models: [],
      }),
    ),
    http.get('*/api/gateway/models', () =>
      HttpResponse.json({
        object: 'list',
        data: [
          { id: 'reva-student-chat', object: 'model', created: 0, owned_by: 'reva-ai-studio', kind: 'chat' },
          { id: 'reva-research-chat', object: 'model', created: 0, owned_by: 'reva-ai-studio', kind: 'chat' },
          { id: 'bge-small-en-v1.5', object: 'model', created: 0, owned_by: 'reva-ai-studio', kind: 'embedding' },
        ],
      }),
    ),
  ];
}

function cellsOf(row: HTMLElement) {
  return within(row)
    .getAllByRole('cell')
    .map((cell) => cell.textContent);
}

describe('model gateway', () => {
  it('shows_requests_in_flight_and_waiting_by_class', async () => {
    server.use(...serveGateway());
    renderStudio({ plugins, nav: adminNav, path });

    const table = await screen.findByRole('table', { name: 'Requests by class right now' });
    expect(cellsOf(within(table).getByRole('row', { name: /Playground/ }))).toEqual(['Playground', '3', '5', '4']);
    expect(screen.getByText('41 of 64')).toBeInTheDocument();
  });

  it('reports_the_last_day_by_class', async () => {
    server.use(...serveGateway());
    renderStudio({ plugins, nav: adminNav, path });

    const table = await screen.findByRole('table', { name: 'Usage by class over the last 24 hours' });
    expect(cellsOf(within(table).getByRole('row', { name: /Live class/ }))).toEqual([
      'Live class',
      '1840',
      '0',
      '97',
      '212',
      '188906',
      '0.0 s',
      '0.6 s',
    ]);
  });

  it('counts_the_chat_page_on_its_own_line_and_totals_everything', async () => {
    server.use(...serveGateway());
    renderStudio({ plugins, nav: adminNav, path });

    const table = await screen.findByRole('table', { name: 'Usage by class over the last 24 hours' });
    expect(cellsOf(within(table).getByRole('row', { name: /Chat \(no class\)/ }))).toEqual([
      'Chat (no class)',
      '60',
      '2',
      '–',
      '3',
      '9094',
      '–',
      '–',
    ]);
    expect(cellsOf(within(table).getByRole('row', { name: /Total/ })).slice(0, 6)).toEqual([
      'Total',
      '1900',
      '2',
      '97',
      '215',
      '198000',
    ]);
  });

  it('saves_new_limits_and_confirms', async () => {
    let saved: unknown;
    server.use(
      ...serveGateway(),
      http.put('*/api/gateway/settings', async ({ request }) => {
        saved = await request.json();
        return HttpResponse.json(saved as object);
      }),
    );
    const { user } = renderStudio({ plugins, nav: adminNav, path });

    const slots = await screen.findByRole('spinbutton', { name: 'Playground slots' });
    await user.clear(slots);
    await user.type(slots, '8');
    await user.click(screen.getByRole('button', { name: 'Save settings' }));

    expect(await screen.findByText('Gateway settings saved. New requests use them at once.')).toBeInTheDocument();
    expect(saved).toMatchObject({ slots: { playground: 8 } });
  });

  it('shows_why_the_settings_were_refused', async () => {
    server.use(
      ...serveGateway(),
      http.put('*/api/gateway/settings', () =>
        HttpResponse.json(
          {
            code: 'invalid_settings',
            message: 'The playground class is given 80 slots, more than the 64 requests allowed in flight in total.',
          },
          { status: 422 },
        ),
      ),
    );
    const { user } = renderStudio({ plugins, nav: adminNav, path });

    await user.click(await screen.findByRole('button', { name: 'Save settings' }));

    expect(await screen.findByText(/more than the 64 requests allowed/)).toHaveAttribute('role', 'alert');
  });

  it('gives_a_lab_its_own_caps_and_class', async () => {
    let saved: unknown;
    server.use(
      ...serveGateway(),
      http.put('*/api/gateway/labs/:lab', async ({ request, params }) => {
        saved = { lab: params.lab, ...((await request.json()) as object) };
        return HttpResponse.json({ lab_id: params.lab, priority: 'live_class', caps: settings.lab_caps });
      }),
    );
    const { user } = renderStudio({ plugins, nav: adminNav, path });

    expect(await screen.findByRole('heading', { name: 'No lab has caps of its own' })).toBeInTheDocument();
    await user.type(screen.getByRole('textbox', { name: 'Lab id' }), 'g09-sentiment');
    await user.click(screen.getByRole('button', { name: 'Save lab caps' }));

    expect(await screen.findByText('Saved the caps for g09-sentiment.')).toBeInTheDocument();
    expect(saved).toMatchObject({ lab: 'g09-sentiment', priority: 'live_class' });
  });

  it('names_people_with_caps_of_their_own', async () => {
    const [person] = users;
    server.use(
      ...serveGateway(
        person === undefined
          ? []
          : [{ user_id: person.id, caps: { prompt_tokens: 2048, completion_tokens: 256 }, reason: 'Exam adjustment' }],
      ),
    );
    renderStudio({ plugins, nav: adminNav, path });

    const table = await screen.findByRole('table', { name: 'People with caps of their own' });
    expect(await within(table).findByText(person?.display_name ?? 'missing fixture')).toBeInTheDocument();
    expect(within(table).getByText('Exam adjustment')).toBeInTheDocument();
  });

  it('lists_each_model_with_what_it_is_used_for', async () => {
    server.use(...serveGateway());
    renderStudio({ plugins, nav: adminNav, path });

    const table = await screen.findByRole('table', { name: 'Models behind the gateway' });
    expect(cellsOf(within(table).getByRole('row', { name: /reva-student-chat/ }))).toEqual([
      'reva-student-chat',
      'Chat',
      'Student',
    ]);
    expect(cellsOf(within(table).getByRole('row', { name: /reva-research-chat/ }))).toEqual([
      'reva-research-chat',
      'Chat',
      'Researcher',
    ]);
    expect(cellsOf(within(table).getByRole('row', { name: /bge-small-en-v1.5/ }))).toEqual([
      'bge-small-en-v1.5',
      'Embeddings',
      '–',
    ]);
  });

  it('queues_a_warm_up_of_the_models', async () => {
    server.use(
      ...serveGateway(),
      http.post('*/api/gateway/warm-up', () => new HttpResponse(null, { status: 202 })),
    );
    const { user } = renderStudio({ plugins, nav: adminNav, path });

    await user.click(await screen.findByRole('button', { name: 'Warm up models' }));

    expect(await screen.findByText('A warm-up request is queued for each chat model.')).toBeInTheDocument();
  });

  it('denies_a_student', async () => {
    renderStudio({ plugins, nav: r0StudentNav, path });

    expect(await screen.findByRole('heading', { name: 'You do not have access to this page' })).toBeInTheDocument();
  });
});
