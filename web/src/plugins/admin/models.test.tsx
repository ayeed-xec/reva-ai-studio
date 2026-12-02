import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { beforeEach, describe, expect, it } from 'vitest';
import { failApi } from '../../mocks/handlers';
import { r0StudentNav } from '../../mocks/navigation';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import { adminConsoleNav, adminHandlers, lakshmi, waitingSwitch } from './admin.fixtures';
import type { ModelSwitch, ModelSwitchRequest } from './api';

const path = '/admin/models';

beforeEach(() => {
  server.use(...adminHandlers);
});

describe('model catalogue', () => {
  it('lists_the_models_of_each_tier_and_says_which_router_did_not_answer', async () => {
    renderStudio({ plugins, nav: adminConsoleNav, path });

    const student = await screen.findByRole('table', { name: 'Models on the student tier' });
    const rows = within(student).getAllByRole('row').slice(1);
    expect(rows).toHaveLength(2);
    expect(rows[0]).toHaveTextContent('student-chat-8b');
    expect(rows[0]).toHaveTextContent('Chat and completions');
    expect(rows[1]).toHaveTextContent('Embeddings');
    expect(screen.getByRole('heading', { name: 'The researcher router did not answer' })).toBeInTheDocument();
    expect(screen.getByText(/connection refused/)).toBeInTheDocument();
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

    const history = await screen.findByRole('table', { name: 'Model switch requests' });
    const rows = within(history).getAllByRole('row').slice(1);
    expect(rows[0]).toHaveTextContent('Add researcher-chat-70b');
    expect(rows[0]).toHaveTextContent('Waiting');
    expect(rows[1]).toHaveTextContent('student-chat-3b to student-chat-8b');
    expect(rows[1]).toHaveTextContent('Completed');
    expect(rows[1]).toHaveTextContent('Switched by the cluster administrator');
  });

  it('says_when_no_switch_has_been_requested', async () => {
    server.use(http.get('*/api/admin/model-switches', () => HttpResponse.json({ switches: [] })));
    renderStudio({ plugins, nav: adminConsoleNav, path });

    expect(await screen.findByRole('heading', { name: 'No switch has been requested' })).toBeInTheDocument();
  });

  it('denies_a_student', async () => {
    renderStudio({ plugins, nav: r0StudentNav, path });

    expect(await screen.findByRole('heading', { name: 'You do not have access to this page' })).toBeInTheDocument();
  });
});
