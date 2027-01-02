import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { beforeEach, describe, expect, it } from 'vitest';
import { failApi, serveApi } from '../../mocks/handlers';
import { r0StudentNav } from '../../mocks/navigation';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import { adminConsoleNav, adminHandlers, lakshmi, waitingSwitch } from './admin.fixtures';
import type { ModelSwitch, ModelSwitchRequest } from './api';

function gatewayAdmin() {
  return serveApi('/api/auth/me', {
    id: '0190c4a2-3333-7000-8000-000000000009',
    display_name: 'Lakshmi Rao',
    roles: ['Admin'],
    permissions: ['admin.configure', 'gateway.configure', 'shell.navigate'],
    everywhere: ['admin.configure', 'gateway.configure', 'shell.navigate'],
    labs: [],
    batches: [],
  });
}

function serveModelsOff() {
  let off: string[] = [];
  const sent: { model: string; on: boolean }[] = [];
  const handlers = [
    http.get('*/api/gateway/model-availability', () =>
      HttpResponse.json({ off: off.map((model) => ({ model, turned_off_at: '2026-12-03T09:00:00Z' })) }),
    ),
    http.put('*/api/gateway/model-availability/:model', async ({ params, request }) => {
      const model = String(params.model);
      const { on } = (await request.json()) as { on: boolean };
      sent.push({ model, on });
      off = on ? off.filter((entry) => entry !== model) : [...off, model];
      return HttpResponse.json({ model, on });
    }),
  ];
  return { handlers, sent };
}

const path = '/admin/models';

beforeEach(() => {
  server.use(...adminHandlers);
});

describe('model catalogue', () => {
  it('lists_the_models_of_each_tier_and_says_which_router_did_not_answer', async () => {
    renderStudio({ plugins, nav: adminConsoleNav, path });

    const student = await screen.findByRole('list', { name: 'Models on the student tier' });
    const rows = within(student).getAllByRole('listitem');
    expect(rows).toHaveLength(2);
    expect(rows[0]).toHaveTextContent('student-chat-8b');
    expect(rows[0]).toHaveTextContent('Chat and completions');
    expect(rows[1]).toHaveTextContent('Embeddings');
    expect(screen.getByRole('heading', { name: 'The researcher router did not answer' })).toBeInTheDocument();
    expect(screen.getByText(/connection refused/)).toBeInTheDocument();
  });

  it('turns_the_embedding_model_off_for_the_gateway_and_on_again', async () => {
    const served = serveModelsOff();
    server.use(gatewayAdmin(), ...served.handlers);
    const { user } = renderStudio({ plugins, nav: adminConsoleNav, path });

    const student = await screen.findByRole('list', { name: 'Models on the student tier' });
    const rowOf = (model: string) => {
      const row = within(student)
        .getAllByRole('listitem')
        .find((item) => within(item).queryByText(model) !== null);
      if (row === undefined) {
        throw new Error(`no row for ${model}`);
      }
      return row;
    };
    const embedRow = () => rowOf('student-embed');
    await user.click(await within(student).findByRole('button', { name: 'Turn off student-embed' }));
    const dialog = await screen.findByRole('dialog', { name: 'Turn off student-embed?' });
    expect(dialog).toHaveTextContent('Nobody can use it through the gateway until you turn it back on');
    await user.click(within(dialog).getByRole('button', { name: 'Turn off' }));

    expect(
      await screen.findByText('student-embed is off for the playground, notebooks and access keys.'),
    ).toBeInTheDocument();
    expect(await within(embedRow()).findByRole('button', { name: 'Turn on student-embed' })).toBeInTheDocument();
    expect(embedRow()).toHaveTextContent('Off');
    expect(rowOf('student-chat-8b')).toHaveTextContent('On');

    await user.click(within(embedRow()).getByRole('button', { name: 'Turn on student-embed' }));

    expect(
      await screen.findByText('student-embed is on again for the playground, notebooks and access keys.'),
    ).toBeInTheDocument();
    expect(await within(embedRow()).findByRole('button', { name: 'Turn off student-embed' })).toBeInTheDocument();
    expect(served.sent).toEqual([
      { model: 'student-embed', on: false },
      { model: 'student-embed', on: true },
    ]);
  });

  it('offers_no_on_off_switch_to_someone_who_cannot_configure_the_gateway', async () => {
    renderStudio({ plugins, nav: adminConsoleNav, path });

    const student = await screen.findByRole('list', { name: 'Models on the student tier' });
    expect(within(student).queryByText('On')).toBeNull();
    expect(within(student).queryByRole('button', { name: /Turn off/ })).toBeNull();
  });

  it('requests_a_switch_away_from_a_served_model_and_confirms_nothing_changed_yet', async () => {
    const sent: ModelSwitchRequest[] = [];
    server.use(
      http.post('*/api/admin/model-switches', async ({ request }) => {
        const body = (await request.json()) as ModelSwitchRequest;
        sent.push(body);
        const recorded: ModelSwitch = {
          ...waitingSwitch,
          tier: body.tier,
          current: body.current ?? null,
          requested: body.requested,
          reason: body.reason,
        };
        return HttpResponse.json(recorded, { status: 201 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: adminConsoleNav, path });

    await user.click(await screen.findByRole('button', { name: 'Request a model switch' }));
    const form = await screen.findByRole('form', { name: 'Request a model switch' });
    await user.selectOptions(within(form).getByRole('combobox', { name: 'Switch away from' }), 'student-chat-8b');
    await user.type(within(form).getByRole('textbox', { name: 'Switch to' }), 'student-chat-14b');
    await user.type(within(form).getByRole('textbox', { name: 'Reason' }), 'Year 3 NLP needs a longer context');
    await user.click(within(form).getByRole('button', { name: 'Request switch' }));

    expect(
      await screen.findByText('Requested student-chat-14b on the student tier. It waits for the cluster administrator.'),
    ).toBeInTheDocument();
    expect(sent).toEqual([
      {
        tier: 'student',
        current: 'student-chat-8b',
        requested: 'student-chat-14b',
        reason: 'Year 3 NLP needs a longer context',
      },
    ]);
  });

  it('offers_only_models_of_the_same_use_to_switch_away_from', async () => {
    const { user } = renderStudio({ plugins, nav: adminConsoleNav, path });

    await user.click(await screen.findByRole('button', { name: 'Request a model switch' }));
    const form = await screen.findByRole('form', { name: 'Request a model switch' });
    const current = within(form).getByRole('combobox', { name: 'Switch away from' });
    expect(within(current).getByRole('option', { name: 'student-chat-8b' })).toBeInTheDocument();
    expect(within(current).queryByRole('option', { name: 'student-embed' })).toBeNull();

    await user.selectOptions(within(form).getByRole('combobox', { name: 'Model use' }), 'Embeddings');

    expect(within(current).getByRole('option', { name: 'student-embed' })).toBeInTheDocument();
    expect(within(current).queryByRole('option', { name: 'student-chat-8b' })).toBeNull();
  });

  it('shows_why_a_switch_was_refused', async () => {
    server.use(
      failApi(
        '/api/admin/model-switches',
        409,
        'A switch on the student router is already waiting for the cluster administrator.',
        'post',
      ),
    );
    const { user } = renderStudio({ plugins, nav: adminConsoleNav, path });

    await user.click(await screen.findByRole('button', { name: 'Request a model switch' }));
    const form = await screen.findByRole('form', { name: 'Request a model switch' });
    await user.type(within(form).getByRole('textbox', { name: 'Switch to' }), 'student-chat-14b');
    await user.type(within(form).getByRole('textbox', { name: 'Reason' }), 'Longer context');
    await user.click(within(form).getByRole('button', { name: 'Request switch' }));

    expect(await within(form).findByRole('alert')).toHaveTextContent('already waiting for the cluster administrator');
  });

  it('records_a_waiting_switch_as_completed_with_a_note', async () => {
    const sent: unknown[] = [];
    server.use(
      http.post(`*/api/admin/model-switches/${waitingSwitch.id}/resolution`, async ({ request }) => {
        sent.push(await request.json());
        const resolved: ModelSwitch = {
          ...waitingSwitch,
          state: 'completed',
          resolution: { by: lakshmi, at: '2026-12-01T12:00:00Z', note: 'Loaded on GPU 1' },
        };
        return HttpResponse.json(resolved);
      }),
    );
    const { user } = renderStudio({ plugins, nav: adminConsoleNav, path });

    const waiting = await screen.findByRole('region', { name: 'Waiting on the researcher tier' });
    const complete = within(waiting).getByRole('button', { name: 'Mark completed' });
    expect(complete).toBeDisabled();
    await user.type(within(waiting).getByRole('textbox', { name: 'Note for the record' }), 'Loaded on GPU 1');
    await user.click(complete);

    expect(await screen.findByText('Recorded the switch to researcher-chat-70b as completed.')).toBeInTheDocument();
    expect(sent).toEqual([{ outcome: 'completed', note: 'Loaded on GPU 1' }]);
  });

  it('lists_every_request_with_its_state_in_words', async () => {
    renderStudio({ plugins, nav: adminConsoleNav, path });

    const history = await screen.findByRole('list', { name: 'Model switch requests' });
    const rows = within(history).getAllByRole('listitem');
    expect(rows[0]).toHaveTextContent('Add researcher-chat-70b');
    expect(rows[0]).toHaveTextContent('Waiting');
    expect(rows[1]).toHaveTextContent('student-chat-3b to student-chat-8b');
    expect(rows[1]).toHaveTextContent('Completed');
    expect(rows[1]).toHaveTextContent('Switched by the cluster administrator');
  });

  it('says_when_no_switch_has_been_requested', async () => {
    server.use(http.get('*/api/admin/model-switches', () => HttpResponse.json({ switches: [] })));
    renderStudio({ plugins, nav: adminConsoleNav, path });

    expect(await screen.findByText('No switch has been requested yet.')).toBeInTheDocument();
  });

  it('denies_a_student', async () => {
    renderStudio({ plugins, nav: r0StudentNav, path });

    expect(await screen.findByRole('heading', { name: 'You do not have access to this page' })).toBeInTheDocument();
  });
});
