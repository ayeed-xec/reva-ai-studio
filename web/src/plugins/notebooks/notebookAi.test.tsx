import { QueryClientProvider } from '@tanstack/react-query';
import { render, screen, waitFor } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { http, HttpResponse } from 'msw';
import { describe, expect, it } from 'vitest';
import { createStudioQueryClient } from '../../app/queryClient';
import { serveApi } from '../../mocks/handlers';
import { server } from '../../mocks/server';
import { NotebookAiPanel } from './NotebookAiPanel';

const experiment = '0190d1a0-0000-7000-8000-0000000000e1';
const lab = '0190d1a0-0000-7000-8000-0000000000a1';
const all = ['explain', 'hint', 'write_code', 'check', 'fix_error'];

interface Options {
  lastError?: string | null;
  accept?: (code: string, mark: boolean) => Promise<boolean>;
}

function renderPanel({ lastError = 'TypeError: bad', accept = () => Promise.resolve(true) }: Options = {}) {
  const queryClient = createStudioQueryClient();
  queryClient.setDefaultOptions({ queries: { retry: false } });
  render(
    <QueryClientProvider client={queryClient}>
      <NotebookAiPanel
        experiment={experiment}
        lab={lab}
        code={() => 'def mean(xs):\n    pass'}
        lastError={lastError}
        accept={accept}
        count={() => ({ aiWritten: 1, total: 3 })}
      />
    </QueryClientProvider>,
  );
  return userEvent.setup();
}

describe('notebook AI panel', () => {
  it('offers_the_five_actions_and_sends_the_code_and_last_error', async () => {
    let asked: unknown = null;
    server.use(
      serveApi('/api/chat/notebook-ai/help', { help: 'full', actions: all, mark_ai_cells: true }),
      http.post('*/api/chat/notebook-ai/ask', async ({ request }) => {
        asked = await request.json();
        return HttpResponse.json({ state: 'answered', help: 'full', answer: 'Sum then divide.', suggestion: null });
      }),
    );
    const user = renderPanel();
    for (const label of ['Explain', 'Hint', 'Write code', 'Check', 'Fix error']) {
      await waitFor(() => {
        expect(screen.getByRole('button', { name: label })).toBeEnabled();
      });
    }
    await user.click(screen.getByRole('button', { name: 'Explain' }));
    expect(await screen.findByText('Sum then divide.')).toBeInTheDocument();
    expect(asked).toEqual({
      action: 'explain',
      experiment_id: experiment,
      lab_id: lab,
      code: 'def mean(xs):\n    pass',
      error: 'TypeError: bad',
    });
  });

  it('disables_write_code_when_the_experiment_allows_hints_only', async () => {
    server.use(
      serveApi('/api/chat/notebook-ai/help', {
        help: 'hints',
        actions: ['explain', 'hint', 'check', 'fix_error'],
        mark_ai_cells: true,
      }),
    );
    renderPanel();
    expect(await screen.findByText(/hints and explanations only/)).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Write code' })).toBeDisabled();
    expect(screen.getByRole('button', { name: 'Hint' })).toBeEnabled();
  });

  it('disables_every_action_when_ai_help_is_off', async () => {
    server.use(serveApi('/api/chat/notebook-ai/help', { help: 'off', actions: [], mark_ai_cells: true }));
    renderPanel();
    expect(await screen.findByText('Your mentor has turned off AI help for this experiment.')).toBeInTheDocument();
    for (const label of ['Explain', 'Hint', 'Write code', 'Check', 'Fix error']) {
      expect(screen.getByRole('button', { name: label })).toBeDisabled();
    }
  });

  it('shows_the_place_in_the_queue_when_the_ai_is_busy', async () => {
    server.use(
      serveApi('/api/chat/notebook-ai/help', { help: 'full', actions: all, mark_ai_cells: true }),
      http.post('*/api/chat/notebook-ai/ask', () => HttpResponse.json({ state: 'busy', position: 3 })),
    );
    const user = renderPanel();
    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Hint' })).toBeEnabled();
    });
    await user.click(screen.getByRole('button', { name: 'Hint' }));
    expect(await screen.findByText(/You are number 3 in the queue/)).toBeInTheDocument();
  });

  it('places_accepted_code_marked_as_ai_written_records_counts_and_asks_questions', async () => {
    const placed: { code: string; mark: boolean }[] = [];
    let counted: unknown = null;
    let answered: unknown = null;
    let acceptedCalls = 0;
    server.use(
      serveApi('/api/chat/notebook-ai/help', { help: 'full', actions: all, mark_ai_cells: true }),
      http.post('*/api/chat/notebook-ai/ask', () =>
        HttpResponse.json({ state: 'answered', help: 'full', answer: 'Try this.', suggestion: 'x = 1' }),
      ),
      http.post('*/api/chat/notebook-ai/experiments/:id/accepted', () => {
        acceptedCalls += 1;
        return new HttpResponse(null, { status: 204 });
      }),
      http.put('*/api/chat/notebook-ai/experiments/:id/cells', async ({ request }) => {
        counted = await request.json();
        return new HttpResponse(null, { status: 204 });
      }),
      http.post('*/api/chat/notebook-ai/questions', () =>
        HttpResponse.json({ state: 'answered', questions: ['What does x hold?', 'Why 1?'] }),
      ),
      http.post('*/api/chat/notebook-ai/answers', async ({ request }) => {
        answered = await request.json();
        return new HttpResponse(null, { status: 204 });
      }),
    );
    const user = renderPanel({
      accept: (code, mark) => {
        placed.push({ code, mark });
        return Promise.resolve(true);
      },
    });
    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Write code' })).toBeEnabled();
    });
    await user.click(screen.getByRole('button', { name: 'Write code' }));
    expect(await screen.findByText('x = 1')).toBeInTheDocument();
    expect(placed).toEqual([]);
    await user.click(screen.getByRole('button', { name: 'Accept' }));
    expect(await screen.findByText(/It has not run/)).toBeInTheDocument();
    expect(placed).toEqual([{ code: 'x = 1', mark: true }]);
    await user.type(await screen.findByRole('textbox', { name: 'What does x hold?' }), 'one');
    await user.type(screen.getByRole('textbox', { name: 'Why 1?' }), 'start');
    expect(counted).toEqual({ ai_written: 1, total: 3 });
    expect(acceptedCalls).toBe(1);
    await user.click(screen.getByRole('button', { name: 'Save answers' }));
    expect(await screen.findByText('Your answers are saved for your mentor.')).toBeInTheDocument();
    expect(answered).toEqual({
      experiment_id: experiment,
      answers: [
        { question: 'What does x hold?', answer: 'one' },
        { question: 'Why 1?', answer: 'start' },
      ],
    });
  });

  it('rejecting_a_suggestion_places_nothing', async () => {
    const placed: string[] = [];
    server.use(
      serveApi('/api/chat/notebook-ai/help', { help: 'full', actions: all, mark_ai_cells: false }),
      http.post('*/api/chat/notebook-ai/ask', () =>
        HttpResponse.json({ state: 'answered', help: 'full', answer: 'Fixed.', suggestion: 'y = 2' }),
      ),
    );
    const user = renderPanel({
      accept: (code) => {
        placed.push(code);
        return Promise.resolve(true);
      },
    });
    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Fix error' })).toBeEnabled();
    });
    await user.click(screen.getByRole('button', { name: 'Fix error' }));
    await user.click(await screen.findByRole('button', { name: 'Reject' }));
    expect(screen.queryByText('y = 2')).not.toBeInTheDocument();
    expect(placed).toEqual([]);
  });

  it('keeps_fix_error_off_until_a_cell_has_failed', async () => {
    server.use(serveApi('/api/chat/notebook-ai/help', { help: 'full', actions: all, mark_ai_cells: true }));
    renderPanel({ lastError: null });
    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Explain' })).toBeEnabled();
    });
    expect(screen.getByRole('button', { name: 'Fix error' })).toBeDisabled();
  });
});
