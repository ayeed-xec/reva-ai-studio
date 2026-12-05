import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it } from 'vitest';
import type { ShellNav } from '../../api/client';
import { holdApi, serveApi } from '../../mocks/handlers';
import { r0StudentNav } from '../../mocks/navigation';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';

const path = '/playground';
const model = 'reva-student-chat';

const playgroundNav: ShellNav = {
  ...r0StudentNav,
  sections: [
    ...r0StudentNav.sections,
    { title: 'AI', entries: [{ plugin: 'gateway', path, label: 'Playground' }] },
  ],
};

function serveModels(ids: readonly string[]) {
  return http.get('*/api/gateway/v1/models', () =>
    HttpResponse.json({
      object: 'list',
      data: ids.map((id) => ({ id, object: 'model', created: 0, owned_by: 'reva-ai-studio', kind: 'chat' })),
    }),
  );
}

function chunk(content: string | null, finish: 'stop' | 'length' | null, completionTokens?: number) {
  return `data: ${JSON.stringify({
    id: 'chatcmpl-1',
    object: 'chat.completion.chunk',
    created: 0,
    model,
    choices: [{ index: 0, delta: content === null ? {} : { content }, finish_reason: finish }],
    ...(completionTokens === undefined
      ? {}
      : { usage: { prompt_tokens: 4, completion_tokens: completionTokens, total_tokens: 4 + completionTokens } }),
  })}\n\n`;
}

function streamAnswer(events: readonly string[], headers: Record<string, string>) {
  return http.post('*/api/gateway/v1/chat/completions', () => {
    const encoder = new TextEncoder();
    const body = new ReadableStream<Uint8Array>({
      start(controller) {
        for (const event of events) {
          controller.enqueue(encoder.encode(event));
        }
        controller.close();
      },
    });
    return new HttpResponse(body, { headers: { 'content-type': 'text/event-stream', ...headers } });
  });
}

async function runPrompt(prompt: string) {
  const { user } = renderStudio({ plugins, nav: playgroundNav, path });
  await user.type(await screen.findByRole('textbox', { name: 'Prompt' }), prompt);
  await user.click(screen.getByRole('button', { name: 'Run' }));
}

describe('playground', () => {
  it('streams_the_answer_with_the_wait_and_the_length_limit', async () => {
    server.use(
      serveModels([model]),
      streamAnswer(
        [chunk('A tensor', null), chunk(' is an array.', null), chunk(null, 'stop', 3), 'data: [DONE]\n\n'],
        { 'x-studio-queue-wait-ms': '1200', 'x-studio-max-tokens': '128' },
      ),
    );

    await runPrompt('What is a tensor?');

    expect(await screen.findByText('A tensor is an array.')).toBeInTheDocument();
    expect(await screen.findByText(/Waited 1 s for the model/)).toHaveTextContent('about 2 of 96 words');
  });

  it('says_when_the_answer_reached_the_token_limit', async () => {
    server.use(
      serveModels([model]),
      streamAnswer([chunk('Once', null), chunk(null, 'length', 1), 'data: [DONE]\n\n'], {
        'x-studio-queue-wait-ms': '0',
        'x-studio-max-tokens': '1',
      }),
    );

    await runPrompt('Tell me a story');

    expect(await screen.findByText('The answer reached the length limit of about 1 words and was cut short.')).toBeInTheDocument();
  });

  it('gives_the_queue_position_when_the_wait_is_too_long', async () => {
    server.use(
      serveModels([model]),
      http.post('*/api/gateway/v1/chat/completions', () =>
        HttpResponse.json(
          {
            error: {
              message: 'You are number 7 in the queue, and the wait is longer than this lab allows. Try again in 12 seconds.',
              type: 'rate_limit_error',
              code: 'queue_full',
              position: 7,
            },
          },
          { status: 429, headers: { 'retry-after': '12' } },
        ),
      ),
    );

    await runPrompt('Hello');

    expect(await screen.findByRole('alert')).toHaveTextContent('You are number 7 in the queue');
  });

  it('shows_the_reason_when_the_answer_breaks_part_way', async () => {
    server.use(
      serveModels([model]),
      streamAnswer(
        [
          chunk('Grad', null),
          `data: ${JSON.stringify({ error: { message: 'The answer stopped part way (router restarted); send the request again.', type: 'server_error', code: 'answer_interrupted' } })}\n\n`,
        ],
        { 'x-studio-queue-wait-ms': '0', 'x-studio-max-tokens': '128' },
      ),
    );

    await runPrompt('Explain gradients');

    expect(await screen.findByRole('alert')).toHaveTextContent('router restarted');
  });

  it('offers_plain_model_names_and_explains_there_is_no_key', async () => {
    server.use(serveModels(['meta-llama/Llama-3.1-8B-Instruct', model]));
    renderStudio({ plugins, nav: playgroundNav, path });

    expect(await screen.findByRole('heading', { name: 'Playground' })).toBeInTheDocument();
    expect(screen.getByText(/You do not need an access key/)).toBeInTheDocument();
    const picker = await screen.findByRole('combobox', { name: 'Choose a model' });
    expect(within(picker).getAllByRole('option').map((option) => option.textContent)).toEqual([
      'Llama 3.1 8B',
      'Class model',
    ]);
    expect(await screen.findByText('Prompts up to 2,048 tokens, answers up to 512 tokens.')).toBeInTheDocument();
  });

  it('leaves_embedding_models_out_of_the_model_picker', async () => {
    server.use(
      http.get('*/api/gateway/v1/models', () =>
        HttpResponse.json({
          object: 'list',
          data: [
            { id: 'meta-llama/Llama-3.1-8B-Instruct', object: 'model', created: 0, owned_by: 'reva-ai-studio', kind: 'chat' },
            { id: model, object: 'model', created: 0, owned_by: 'reva-ai-studio', kind: 'chat' },
            { id: 'bge-small-en-v1.5', object: 'model', created: 0, owned_by: 'reva-ai-studio', kind: 'embedding' },
          ],
        }),
      ),
    );
    renderStudio({ plugins, nav: playgroundNav, path });

    const picker = await screen.findByRole('combobox', { name: 'Choose a model' });
    expect(within(picker).getAllByRole('option').map((option) => option.textContent)).toEqual([
      'Llama 3.1 8B',
      'Class model',
    ]);
  });

  it('starts_a_researcher_on_a_researcher_model', async () => {
    server.use(
      serveModels(['Llama-3.2-1B-Instruct', 'Qwen3.8-27B-FP8']),
      serveApi('/api/chat/models', {
        models: [
          { id: 'Llama-3.2-1B-Instruct', tier: 'student', vision: false },
          { id: 'Qwen3.8-27B-FP8', tier: 'researcher', vision: false },
        ],
        embedding_models: [],
      }),
    );
    renderStudio({
      plugins,
      nav: {
        person: { display_name: 'Diya Patel', roles: ['Researcher'] },
        sections: [{ title: 'AI', entries: [{ plugin: 'gateway', path, label: 'Playground' }] }],
      },
      path,
    });

    expect(await screen.findByRole('combobox', { name: 'Choose a model' })).toHaveValue('Qwen3.8-27B-FP8');
  });

  it('starts_with_a_clear_empty_answer_panel', async () => {
    server.use(serveModels([model]));
    renderStudio({ plugins, nav: playgroundNav, path });

    expect(await screen.findByText('Type a question below and press Run. The answer appears here as it is written.')).toBeInTheDocument();
  });

  it('says_when_the_answer_came_without_waiting', async () => {
    server.use(
      serveModels([model]),
      streamAnswer([chunk('Hi', null), chunk(null, 'stop', 1), 'data: [DONE]\n\n'], {
        'x-studio-queue-wait-ms': '0',
        'x-studio-max-tokens': '128',
      }),
    );

    await runPrompt('Hello');

    expect(await screen.findByText(/Answered without waiting/)).toBeInTheDocument();
  });

  it('shows_loading_while_the_models_are_fetched', async () => {
    server.use(holdApi('/api/gateway/v1/models'));
    renderStudio({ plugins, nav: playgroundNav, path });

    expect(await screen.findByText('Loading the models')).toBeInTheDocument();
  });

  it('says_when_no_model_is_served', async () => {
    server.use(serveModels([]));
    renderStudio({ plugins, nav: playgroundNav, path });

    expect(await screen.findByRole('heading', { name: 'The class model is not available right now' })).toBeInTheDocument();
  });

  it('offers_retry_when_the_models_cannot_be_loaded', async () => {
    server.use(
      http.get('*/api/gateway/v1/models', () =>
        HttpResponse.json(
          { error: { message: 'The inference service could not be reached.', type: 'server_error', code: 'inference_unavailable' } },
          { status: 503 },
        ),
      ),
    );
    renderStudio({ plugins, nav: playgroundNav, path });

    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent('The inference service could not be reached.');
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument();
  });

  it('denies_a_person_without_the_playground', async () => {
    renderStudio({ plugins, nav: r0StudentNav, path });

    expect(await screen.findByRole('heading', { name: 'You do not have access to this page' })).toBeInTheDocument();
  });
});
