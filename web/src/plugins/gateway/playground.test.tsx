import { screen } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it } from 'vitest';
import type { ShellNav } from '../../api/client';
import { holdApi } from '../../mocks/handlers';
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
      data: ids.map((id) => ({ id, object: 'model', created: 0, owned_by: 'reva-ai-studio' })),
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
  it('streams_the_answer_with_the_queue_wait_and_the_token_limit', async () => {
    server.use(
      serveModels([model]),
      streamAnswer(
        [chunk('A tensor', null), chunk(' is an array.', null), chunk(null, 'stop', 3), 'data: [DONE]\n\n'],
        { 'x-studio-queue-wait-ms': '1200', 'x-studio-max-tokens': '128' },
      ),
    );

    await runPrompt('What is a tensor?');

    expect(await screen.findByText('A tensor is an array.')).toBeInTheDocument();
    expect(await screen.findByText(/Waited 1\.2 s in the queue/)).toHaveTextContent('3 of 128 tokens');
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

    expect(await screen.findByText('The answer reached the 1-token limit and was cut short.')).toBeInTheDocument();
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

  it('shows_loading_while_the_models_are_fetched', async () => {
    server.use(holdApi('/api/gateway/v1/models'));
    renderStudio({ plugins, nav: playgroundNav, path });

    expect(await screen.findByText('Loading the models')).toBeInTheDocument();
  });

  it('says_when_no_model_is_served', async () => {
    server.use(serveModels([]));
    renderStudio({ plugins, nav: playgroundNav, path });

    expect(await screen.findByRole('heading', { name: 'No chat model is being served' })).toBeInTheDocument();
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
