import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it } from 'vitest';
import { failApi, holdApi, serveApi, streamChat } from '../../mocks/handlers';
import { r0AdminNav, r0FacultyNav, r0StudentNav } from '../../mocks/navigation';
import { studentModel } from '../../mocks/r0';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';

const mixed = {
  models: [
    { id: 'Llama-3.2-1B-Instruct', tier: 'student' },
    { id: 'Qwen3.8-27B-FP8', tier: 'researcher' },
  ],
  tiers: [], embedding_models: [],
};

describe('chat', () => {
  it('shows_loading_while_the_models_are_fetched', async () => {
    server.use(holdApi('/api/chat/models'));
    renderStudio({ plugins, path: '/chat' });

    expect(await screen.findByText('Loading the models')).toBeInTheDocument();
  });

  it('streams_the_answer_into_the_conversation', async () => {
    const { user } = renderStudio({ plugins, path: '/chat' });

    await user.type(await screen.findByRole('textbox', { name: 'Message' }), 'What is gradient descent?');
    await user.click(screen.getByRole('button', { name: 'Send' }));

    const conversation = await screen.findByRole('list', { name: 'Conversation' });
    expect(await within(conversation).findByText('Gradient descent steps downhill.')).toBeInTheDocument();
    expect(within(conversation).getByText('What is gradient descent?')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'New chat' })).toBeEnabled();
  });

  it('starts_with_a_clear_empty_state_and_example_questions', async () => {
    const { user } = renderStudio({ plugins, path: '/chat' });

    expect(await screen.findByRole('heading', { name: 'What do you want to understand?' })).toBeInTheDocument();
    expect(screen.queryByText(/access key/)).toBeNull();
    expect(screen.getAllByText(/It can be wrong, so check important answers/).length).toBeGreaterThan(0);
    await user.click(screen.getByRole('button', { name: 'What is overfitting and how do I spot it?' }));

    const conversation = await screen.findByRole('list', { name: 'Conversation' });
    expect(within(conversation).getByText('What is overfitting and how do I spot it?')).toBeInTheDocument();
    expect(screen.getByRole('textbox', { name: 'Message' })).toHaveValue('');
  });

  it('offers_plain_model_names_and_never_the_raw_id', async () => {
    server.use(
      serveApi('/api/chat/models', {
        models: [
          { id: 'meta-llama/Llama-3.1-8B-Instruct', tier: 'student' },
          { id: 'reva-student-chat', tier: 'student' },
        ],
        tiers: [], embedding_models: [],
      }),
    );
    renderStudio({ plugins, path: '/chat' });

    const picker = await screen.findByRole('combobox', { name: 'Choose a model' });
    expect(within(picker).getAllByRole('option').map((option) => option.textContent)).toEqual([
      'Llama 3.1 8B (Student)',
      'Class model (Student)',
    ]);
    expect(screen.queryByText(/meta-llama/)).toBeNull();
  });

  it('offers_student_and_researcher_models_with_their_tier_and_starts_on_the_student_one', async () => {
    server.use(
      serveApi('/api/chat/models', {
        models: [
          { id: 'Llama-3.2-1B-Instruct', tier: 'student' },
          { id: 'Qwen3.8-27B-FP8', tier: 'researcher' },
        ],
        tiers: [], embedding_models: [],
      }),
    );
    renderStudio({ plugins, path: '/chat' });

    const picker = await screen.findByRole('combobox', { name: 'Choose a model' });
    expect(within(picker).getAllByRole('option').map((option) => option.textContent)).toEqual([
      'Llama 3.2 1B (Student)',
      'Qwen3.8 27B FP8 (Researcher)',
    ]);
    expect(picker).toHaveValue('Llama-3.2-1B-Instruct');
  });

  it('calls_a_single_model_the_class_model_and_still_shows_it', async () => {
    renderStudio({ plugins, path: '/chat' });

    expect(await screen.findByText(/Answers come from the class model\./)).toBeInTheDocument();
    expect(screen.queryByRole('combobox', { name: 'Choose a model' })).toBeNull();
    expect(screen.getByText('Class model (Student)')).toBeInTheDocument();
  });

  it('names_the_model_for_a_student_as_the_class_model', async () => {
    server.use(serveApi('/api/chat/models', { models: [{ id: 'Llama-3.2-1B-Instruct', tier: 'student' }], tiers: [], embedding_models: [] }));
    renderStudio({ plugins, nav: r0StudentNav, path: '/chat' });

    expect(await screen.findByText('Llama 3.2 1B (Student)')).toBeInTheDocument();
    expect(screen.getByText(/Answers come from the class model, Llama 3\.2 1B\./)).toBeInTheDocument();
    expect(screen.getByText('Ask the class model (Llama 3.2 1B) anything about your course.')).toBeInTheDocument();
  });

  it('names_the_selected_model_for_an_admin_without_calling_it_the_class_model', async () => {
    server.use(serveApi('/api/chat/models', mixed));
    const { user } = renderStudio({ plugins, nav: r0AdminNav, path: '/chat' });

    expect(await screen.findByText(/Answers come from Llama 3\.2 1B\./)).toBeInTheDocument();
    expect(screen.getByText(/Ask Llama 3\.2 1B anything/)).toBeInTheDocument();
    await user.selectOptions(screen.getByRole('combobox', { name: 'Choose a model' }), 'Qwen3.8-27B-FP8');

    expect(screen.getByText(/Answers come from Qwen3\.8 27B FP8\./)).toBeInTheDocument();
    expect(screen.getByText(/Ask Qwen3\.8 27B FP8 anything/)).toBeInTheDocument();
    expect(screen.queryByText(/class model/)).toBeNull();
  });

  it('labels_each_answer_with_its_model_and_keeps_the_conversation_when_switching', async () => {
    server.use(serveApi('/api/chat/models', mixed));
    const { user } = renderStudio({ plugins, nav: r0AdminNav, path: '/chat' });

    await user.type(await screen.findByRole('textbox', { name: 'Message' }), 'First question');
    await user.click(screen.getByRole('button', { name: 'Send' }));
    const conversation = await screen.findByRole('list', { name: 'Conversation' });
    await within(conversation).findByText('Gradient descent steps downhill.');
    await user.selectOptions(screen.getByRole('combobox', { name: 'Choose a model' }), 'Qwen3.8-27B-FP8');
    expect(screen.getByText(/Switching keeps this conversation/)).toBeInTheDocument();
    await user.type(screen.getByRole('textbox', { name: 'Message' }), 'Second question');
    await user.click(screen.getByRole('button', { name: 'Send' }));

    await within(conversation).findByText('Second question');
    const [first, second] = within(conversation).getAllByRole('listitem');
    expect(first).toHaveTextContent(/First question.*Llama 3\.2 1B/);
    expect(second).toHaveTextContent(/Second question.*Qwen3\.8 27B FP8/);
  });

  it('preselects_the_model_named_in_the_address', async () => {
    server.use(serveApi('/api/chat/models', mixed));
    renderStudio({ plugins, nav: r0AdminNav, path: '/chat?model=Qwen3.8-27B-FP8' });

    expect(await screen.findByRole('combobox', { name: 'Choose a model' })).toHaveValue('Qwen3.8-27B-FP8');
  });

  it('ignores_an_address_model_the_caller_may_not_use', async () => {
    server.use(serveApi('/api/chat/models', { models: [mixed.models[0]], tiers: [], embedding_models: [] }));
    renderStudio({ plugins, nav: r0StudentNav, path: '/chat?model=Qwen3.8-27B-FP8' });

    expect(await screen.findByText('Llama 3.2 1B (Student)')).toBeInTheDocument();
    expect(screen.queryByText(/Qwen/)).toBeNull();
  });

  it('attaches_a_file_sends_its_id_and_warns_when_the_model_cannot_read_images', async () => {
    let sent: unknown;
    server.use(
      http.post('*/api/chat/attachments', () =>
        HttpResponse.json({ id: 'a1', name: 'scan.png', kind: 'png', notes: [], images: 1, characters: 0 }),
      ),
      http.post('*/api/chat/completions', async ({ request }) => {
        sent = await request.json();
        return new HttpResponse('data: {"type":"done","finish_reason":"stop"}\n\n', {
          headers: { 'content-type': 'text/event-stream' },
        });
      }),
    );
    const { user } = renderStudio({ plugins, path: '/chat' });

    await user.upload(
      await screen.findByLabelText(/Attach files/),
      new File([new Uint8Array([137, 80, 78, 71])], 'scan.png', { type: 'image/png' }),
    );

    const attached = await screen.findByRole('list', { name: 'Attached files' });
    expect(within(attached).getByText('scan.png')).toBeInTheDocument();
    expect(screen.getByText(/This model cannot read images/)).toBeInTheDocument();
    await user.type(screen.getByRole('textbox', { name: 'Message' }), 'What does this show?');
    await user.click(screen.getByRole('button', { name: 'Send' }));

    expect(await screen.findByText('Attached: scan.png')).toBeInTheDocument();
    expect(JSON.stringify(sent)).toContain('"attachments":["a1"]');
  });

  it('removes_an_attached_file_before_sending', async () => {
    server.use(
      http.post('*/api/chat/attachments', () =>
        HttpResponse.json({ id: 'a2', name: 'data.csv', kind: 'csv', notes: [], images: 0, characters: 20 }),
      ),
    );
    const { user } = renderStudio({ plugins, path: '/chat' });

    await user.upload(await screen.findByLabelText(/Attach files/), new File(['a,b\n1,2\n'], 'data.csv', { type: 'text/csv' }));
    await user.click(await screen.findByRole('button', { name: 'Remove data.csv' }));

    expect(screen.queryByRole('list', { name: 'Attached files' })).toBeNull();
    expect(screen.queryByText(/This model cannot read images/)).toBeNull();
  });

  it('says_when_the_answer_reached_the_length_limit', async () => {
    server.use(
      streamChat([
        'event: token\ndata: {"text":"Gradient"}\n\n',
        'event: done\ndata: {"reason":"length","prompt_tokens":4,"completion_tokens":1}\n\n',
      ]),
    );
    const { user } = renderStudio({ plugins, path: '/chat' });

    await user.type(await screen.findByRole('textbox', { name: 'Message' }), 'Explain backpropagation');
    await user.click(screen.getByRole('button', { name: 'Send' }));

    expect(await screen.findByText(/was cut short/)).toBeInTheDocument();
  });

  it('shows_the_reason_when_the_model_service_is_down', async () => {
    server.use(failApi('/api/chat/completions', 503, 'The model service is not answering.', 'post'));
    const { user } = renderStudio({ plugins, path: '/chat' });

    await user.type(await screen.findByRole('textbox', { name: 'Message' }), 'Hello');
    await user.click(screen.getByRole('button', { name: 'Send' }));

    expect(await screen.findByRole('alert')).toHaveTextContent('The model service is not answering.');
  });

  it('says_when_no_model_is_served', async () => {
    server.use(serveApi('/api/chat/models', { models: [], tiers: [], embedding_models: [] }));
    renderStudio({ plugins, path: '/chat' });

    expect(await screen.findByRole('heading', { name: 'The class model is not available right now' })).toBeInTheDocument();
  });

  it('offers_retry_when_the_models_cannot_be_loaded', async () => {
    server.use(failApi('/api/chat/models', 503, 'Inference is starting.'));
    renderStudio({ plugins, path: '/chat' });

    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent('The model list could not be loaded');
    expect(within(alert).getByRole('button', { name: 'Try again' })).toBeInTheDocument();
  });

  it('shows_denied_when_the_server_refuses_chat', async () => {
    server.use(failApi('/api/chat/models', 403, 'chat.use is required'));
    renderStudio({ plugins, path: '/chat' });

    expect(await screen.findByRole('heading', { name: 'You do not have access to this page' })).toBeInTheDocument();
  });
});

describe('models', () => {
  it('captions_the_list_for_a_student_as_models_for_classes', async () => {
    renderStudio({ plugins, nav: r0StudentNav, path: '/models' });

    expect(await screen.findByRole('list', { name: 'Models for classes' })).toBeInTheDocument();
  });

  it('lists_the_student_models_for_faculty', async () => {
    renderStudio({ plugins, nav: r0FacultyNav, path: '/models' });

    const table = await screen.findByRole('table', { name: 'Models you can use' });
    expect(within(table).getByText(studentModel)).toBeInTheDocument();
  });

  it('marks_the_embedding_models_apart_from_the_chat_models', async () => {
    server.use(
      serveApi('/api/chat/models', {
        models: [{ id: studentModel, tier: 'student' }],
        tiers: [], embedding_models: [{ id: 'bge-small-en-v1.5', tier: 'student' }],
      }),
    );
    renderStudio({ plugins, nav: r0FacultyNav, path: '/models' });

    const table = await screen.findByRole('table', { name: 'Models you can use' });
    expect(within(table).getByRole('row', { name: new RegExp(studentModel) })).toHaveTextContent('Chat');
    expect(within(table).getByRole('row', { name: /bge-small-en-v1\.5/ })).toHaveTextContent('Embeddings');
  });

  it('says_a_tier_whose_router_is_down_is_not_running', async () => {
    server.use(
      serveApi('/api/chat/models', {
        models: [{ id: studentModel, tier: 'student' }],
        tiers: [
          { tier: 'student', running: true },
          { tier: 'researcher', running: false },
        ],
        embedding_models: [],
      }),
    );
    renderStudio({ plugins, nav: r0FacultyNav, path: '/models' });

    expect(await screen.findByText(/Researcher tier: not running/)).toBeInTheDocument();
  });

  it('shows_the_tier_of_each_model', async () => {
    server.use(
      serveApi('/api/chat/models', {
        models: [
          { id: 'Llama-3.2-1B-Instruct', tier: 'student' },
          { id: 'Qwen3.8-27B-FP8', tier: 'researcher' },
        ],
        tiers: [], embedding_models: [{ id: 'bge-small-en-v1.5', tier: 'student' }],
      }),
    );
    renderStudio({ plugins, nav: r0FacultyNav, path: '/models' });

    const table = await screen.findByRole('table', { name: 'Models you can use' });
    expect(within(table).getByRole('columnheader', { name: 'Tier' })).toBeInTheDocument();
    expect(within(table).getByRole('row', { name: /Llama-3\.2-1B-Instruct/ })).toHaveTextContent('Student');
    expect(within(table).getByRole('row', { name: /Qwen3\.8-27B-FP8/ })).toHaveTextContent('Researcher');
    expect(within(table).getByRole('row', { name: /bge-small-en-v1\.5/ })).toHaveTextContent('Student');
  });

  it('links_each_chat_model_to_chat_with_it_chosen', async () => {
    server.use(
      serveApi('/api/chat/models', { ...mixed, tiers: [], embedding_models: [{ id: 'bge-small-en-v1.5', tier: 'student' }] }),
    );
    renderStudio({ plugins, nav: r0AdminNav, path: '/models' });

    const table = await screen.findByRole('table', { name: 'Models you can use' });
    expect(within(table).getByRole('link', { name: 'Qwen3.8 27B FP8' })).toHaveAttribute('href', '/chat?model=Qwen3.8-27B-FP8');
    expect(within(table).getByRole('link', { name: 'Llama 3.2 1B' })).toHaveAttribute('href', '/chat?model=Llama-3.2-1B-Instruct');
    expect(within(table).queryByRole('link', { name: /bge/i })).toBeNull();
  });

  it('says_when_no_model_is_served', async () => {
    server.use(serveApi('/api/chat/models', { models: [], tiers: [], embedding_models: [] }));
    renderStudio({ plugins, path: '/models' });

    expect(await screen.findByRole('heading', { name: 'The class model is not available right now' })).toBeInTheDocument();
  });

  it('shows_loading_while_the_models_are_fetched', async () => {
    server.use(holdApi('/api/chat/models'));
    renderStudio({ plugins, path: '/models' });
    expect(await screen.findByText('Loading the models')).toBeInTheDocument();
  });

  it('shows_denied_when_the_server_refuses', async () => {
    server.use(failApi('/api/chat/models', 403, 'chat.use is required'));
    renderStudio({ plugins, path: '/models' });

    expect(await screen.findByRole('heading', { name: 'You do not have access to this page' })).toBeInTheDocument();
  });

  it('offers_retry_when_the_models_cannot_be_loaded', async () => {
    server.use(failApi('/api/chat/models', 503, 'Inference is starting.'));
    renderStudio({ plugins, path: '/models' });

    expect(await screen.findByRole('alert')).toHaveTextContent('Inference is starting.');
  });
});

describe('saved chats', () => {
  const saved = {
    id: '0190c4a2-8888-7000-8000-000000000001',
    title: 'What is a tensor?',
    model: studentModel,
    turns: [
      {
        model: studentModel,
        question: 'What is a tensor?',
        answer: 'A tensor is an array with any number of axes.',
        status: 'complete',
        attachments: [],
      },
    ],
    created_at: '2026-12-04T05:00:00Z',
    updated_at: '2026-12-04T05:02:00Z',
  };

  it('saves_a_chat_after_its_first_answer_and_updates_it_after_the_next', async () => {
    const sent: { method: string; questions: string[] }[] = [];
    server.use(
      http.post('*/api/chat/conversations', async ({ request }) => {
        const form = (await request.json()) as { turns: { question: string }[] };
        sent.push({ method: 'POST', questions: form.turns.map((turn) => turn.question) });
        return HttpResponse.json({ ...saved, turns: form.turns }, { status: 201 });
      }),
      http.put('*/api/chat/conversations/:id', async ({ request, params }) => {
        const form = (await request.json()) as { turns: { question: string }[] };
        sent.push({ method: `PUT ${String(params.id)}`, questions: form.turns.map((turn) => turn.question) });
        return HttpResponse.json({ ...saved, turns: form.turns });
      }),
    );
    const { user } = renderStudio({ plugins, path: '/chat' });

    await user.type(await screen.findByRole('textbox', { name: 'Message' }), 'First question');
    await user.click(screen.getByRole('button', { name: 'Send' }));
    await screen.findByText('Gradient descent steps downhill.');
    await user.type(screen.getByRole('textbox', { name: 'Message' }), 'Second question');
    await user.click(screen.getByRole('button', { name: 'Send' }));

    await expect.poll(() => sent.length).toBe(2);
    expect(sent).toEqual([
      { method: 'POST', questions: ['First question'] },
      { method: `PUT ${saved.id}`, questions: ['First question', 'Second question'] },
    ]);
  });

  it('opens_an_earlier_chat_from_the_list', async () => {
    server.use(
      serveApi('/api/chat/conversations', {
        conversations: [{ id: saved.id, title: saved.title, model: saved.model, turns: 1, updated_at: saved.updated_at }],
      }),
      serveApi(`/api/chat/conversations/${saved.id}`, saved),
    );
    const { user } = renderStudio({ plugins, path: '/chat' });

    const list = await screen.findByRole('list', { name: 'Earlier chats' });
    expect(within(list).getByText('4 Dec 2026, 10:32 · 1 question')).toBeInTheDocument();
    await user.click(within(list).getByRole('button', { name: /What is a tensor\?/ }));

    const conversation = await screen.findByRole('list', { name: 'Conversation' });
    expect(await within(conversation).findByText('A tensor is an array with any number of axes.')).toBeInTheDocument();
    expect(within(list).getByRole('button', { name: /What is a tensor\?/ })).toHaveAttribute('aria-current', 'true');
  });

  it('marks_where_an_earlier_chat_was_summarized_and_shows_the_summary_on_request', async () => {
    const long = {
      ...saved,
      turns: [
        saved.turns[0],
        { ...saved.turns[0], question: 'And a matrix?', answer: 'A matrix is a tensor with two axes.' },
      ],
      compaction: { turns: 1, summary: 'Facts: a tensor is an array with any number of axes.' },
    };
    server.use(
      serveApi('/api/chat/conversations', {
        conversations: [{ id: saved.id, title: saved.title, model: saved.model, turns: 2, updated_at: saved.updated_at }],
      }),
      serveApi(`/api/chat/conversations/${saved.id}`, long),
    );
    const { user } = renderStudio({ plugins, path: '/chat' });

    await user.click(await screen.findByRole('button', { name: /What is a tensor\?/ }));

    const conversation = await screen.findByRole('list', { name: 'Conversation' });
    await within(conversation).findByText('A matrix is a tensor with two axes.');
    const [first, marker, second] = within(conversation).getAllByRole('listitem');
    expect(first).toHaveTextContent('What is a tensor?');
    expect(marker).toHaveTextContent(/^Earlier messages summarized\. The model now reads a summary of the first question/);
    expect(second).toHaveTextContent('And a matrix?');
    expect(within(conversation).getByText('A tensor is an array with any number of axes.')).toBeVisible();
    const summary = within(conversation).getByText('Facts: a tensor is an array with any number of axes.');
    expect(summary).not.toBeVisible();
    await user.click(within(conversation).getByText(/Earlier messages summarized/));
    expect(summary).toBeVisible();
  });

  it('sends_the_saved_chat_with_each_question_and_marks_a_summary_made_while_answering', async () => {
    const bodies: unknown[] = [];
    server.use(
      serveApi('/api/chat/conversations', {
        conversations: [{ id: saved.id, title: saved.title, model: saved.model, turns: 1, updated_at: saved.updated_at }],
      }),
      http.post('*/api/chat/conversations', async ({ request }) => {
        const form = (await request.json()) as { turns: unknown[] };
        return HttpResponse.json({ ...saved, turns: form.turns }, { status: 201 });
      }),
      http.put('*/api/chat/conversations/:id', async ({ request }) => {
        const form = (await request.json()) as { turns: unknown[] };
        return HttpResponse.json({ ...saved, turns: form.turns });
      }),
      http.post('*/api/chat/completions', async ({ request }) => {
        bodies.push(await request.json());
        const events = [
          ...(bodies.length === 2
            ? ['event: compacted\ndata: {"turns":1,"summary":"Facts: the first answer."}\n\n']
            : []),
          `event: token\ndata: {"text":"Answer ${String(bodies.length)}."}\n\n`,
          'event: done\ndata: {"reason":"stop","prompt_tokens":4,"completion_tokens":2}\n\n',
        ];
        return new HttpResponse(events.join(''), { headers: { 'content-type': 'text/event-stream' } });
      }),
    );
    const { user } = renderStudio({ plugins, path: '/chat' });

    await user.type(await screen.findByRole('textbox', { name: 'Message' }), 'First question');
    await user.click(screen.getByRole('button', { name: 'Send' }));
    const conversation = await screen.findByRole('list', { name: 'Conversation' });
    await within(conversation).findByText('Answer 1.');
    expect(within(conversation).queryByText(/Earlier messages summarized/)).toBeNull();
    await expect.poll(() => screen.getByRole('button', { name: /What is a tensor\?/ })).toHaveAttribute('aria-current', 'true');
    await user.type(screen.getByRole('textbox', { name: 'Message' }), 'Second question');
    await user.click(screen.getByRole('button', { name: 'Send' }));
    await within(conversation).findByText('Answer 2.');

    expect(bodies[0]).not.toHaveProperty('conversation_id');
    expect(bodies[1]).toHaveProperty('conversation_id', saved.id);
    const items = within(conversation).getAllByRole('listitem');
    expect(items.map((item) => item.dataset.marker ?? 'turn')).toEqual(['turn', 'summary', 'turn']);
  });

  it('asks_the_same_question_again_after_a_failure_and_saves_the_answer', async () => {
    const kept: { question: string; status: string }[][] = [];
    server.use(
      failApi('/api/chat/completions', 503, 'The model service is not answering.', 'post'),
      http.post('*/api/chat/conversations', async ({ request }) => {
        const form = (await request.json()) as { turns: { question: string; status: string }[] };
        kept.push(form.turns.map(({ question, status }) => ({ question, status })));
        return HttpResponse.json({ ...saved, turns: form.turns }, { status: 201 });
      }),
    );
    const { user } = renderStudio({ plugins, path: '/chat' });
    await user.type(await screen.findByRole('textbox', { name: 'Message' }), 'Hello');
    await user.click(screen.getByRole('button', { name: 'Send' }));
    await screen.findByRole('alert');
    server.use(
      streamChat([
        'event: token\ndata: {"text":"Back again."}\n\n',
        'event: done\ndata: {"reason":"stop","prompt_tokens":4,"completion_tokens":1}\n\n',
      ]),
    );
    await user.click(screen.getByRole('button', { name: 'Ask again' }));

    const conversation = screen.getByRole('list', { name: 'Conversation' });
    expect(await within(conversation).findByText('Back again.')).toBeInTheDocument();
    expect(within(conversation).getAllByRole('listitem')).toHaveLength(1);
    expect(screen.queryByText('The model service is not answering.')).toBeNull();
    await expect.poll(() => kept).toEqual([[{ question: 'Hello', status: 'complete' }]]);
  });

  it('says_in_plain_words_that_the_connection_is_gone', async () => {
    server.use(http.post('*/api/chat/completions', () => HttpResponse.error()));
    const { user } = renderStudio({ plugins, path: '/chat' });
    await user.type(await screen.findByRole('textbox', { name: 'Message' }), 'Hello');
    await user.click(screen.getByRole('button', { name: 'Send' }));

    expect(await screen.findByRole('alert')).toHaveTextContent('The studio could not be reached.');
    expect(screen.getByRole('button', { name: 'Ask again' })).toBeInTheDocument();
  });

  it('deletes_a_saved_chat_only_after_a_confirmation', async () => {
    const deleted: string[] = [];
    server.use(
      serveApi('/api/chat/conversations', {
        conversations: [{ id: saved.id, title: saved.title, model: saved.model, turns: 1, updated_at: saved.updated_at }],
      }),
      serveApi(`/api/chat/conversations/${saved.id}`, saved),
      http.delete('*/api/chat/conversations/:id', ({ params }) => {
        deleted.push(String(params.id));
        return new HttpResponse(null, { status: 204 });
      }),
    );
    const { user } = renderStudio({ plugins, path: '/chat' });
    await user.click(await screen.findByRole('button', { name: /What is a tensor\?/ }));
    await user.click(await screen.findByRole('button', { name: 'Delete this chat' }));
    expect(deleted).toEqual([]);
    await user.click(within(screen.getByRole('dialog')).getByRole('button', { name: 'Delete' }));

    expect(await screen.findByRole('heading', { name: 'What do you want to understand?' })).toBeInTheDocument();
    expect(deleted).toEqual([saved.id]);
  });

  it('says_how_the_chat_teaches', async () => {
    renderStudio({ plugins, path: '/chat' });
    expect(await screen.findByText('Tutor mode, standard: hints before answers')).toBeInTheDocument();
  });

  it('says_a_researcher_gets_direct_answers_from_a_researcher_model', async () => {
    server.use(
      serveApi('/api/chat/models', mixed),
      serveApi('/api/chat/teaching', { mode: 'direct', strictness: null }),
    );
    renderStudio({
      plugins,
      nav: {
        person: { display_name: 'Diya Patel', roles: ['Researcher'] },
        sections: [{ title: 'Learn', entries: [{ plugin: 'chat', path: '/chat', label: 'Chat' }] }],
      },
      path: '/chat',
    });

    expect(await screen.findByText('Direct answers')).toBeInTheDocument();
    expect(screen.getByRole('combobox', { name: 'Choose a model' })).toHaveValue('Qwen3.8-27B-FP8');
  });

  it('keeps_the_question_on_the_right_and_the_message_box_in_view', async () => {
    const { user } = renderStudio({ plugins, path: '/chat' });
    await user.type(await screen.findByRole('textbox', { name: 'Message' }), 'Where am I?');
    await user.click(screen.getByRole('button', { name: 'Send' }));

    const question = await screen.findByText('Where am I?');
    expect(question.closest('[data-speaker="you"]')).toHaveClass('self-end');
    expect(screen.getByRole('form', { name: 'Send a message' })).toHaveClass('sticky');
  });
});
