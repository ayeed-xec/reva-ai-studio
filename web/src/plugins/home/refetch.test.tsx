import { QueryClient, QueryClientProvider, type UseQueryResult } from '@tanstack/react-query';
import { render, screen, waitFor } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { MemoryRouter } from 'react-router';
import { describe, expect, it } from 'vitest';
import { server } from '../../mocks/server';
import { TaskCard } from './TaskCard';
import { StudioAtAGlance } from './TaskCards';
import { homeQueries } from './homeQueries';

const overview = {
  from: '2026-11-29',
  to: '2026-12-05',
  totals: { active_users: 42, new_users: 3, sessions: 118, gpu_hours: 12.25, chat_turns: 300, requests: 940 },
  series: [],
  retention: [],
};

describe('home figures on a failed background refetch', () => {
  it('keeps_the_studio_figures_when_a_refetch_fails', async () => {
    let calls = 0;
    server.use(
      http.get('*/api/insights/overview', () => {
        calls += 1;
        return calls === 1
          ? HttpResponse.json(overview)
          : HttpResponse.json({ code: 'internal', message: 'Down.' }, { status: 500 });
      }),
    );
    const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
    render(
      <QueryClientProvider client={client}>
        <MemoryRouter>
          <StudioAtAGlance />
        </MemoryRouter>
      </QueryClientProvider>,
    );
    expect(await screen.findByText('42')).toBeInTheDocument();
    await client.refetchQueries({ queryKey: homeQueries.insights.queryKey });
    await waitFor(() => {
      expect(client.getQueryState(homeQueries.insights.queryKey)?.status).toBe('error');
    });
    expect(screen.getByText('42')).toBeInTheDocument();
    expect(screen.queryByText('The figures could not be loaded')).not.toBeInTheDocument();
  });

  it('keeps_a_task_card_summary_when_a_refetch_fails', () => {
    const query = {
      isPending: false,
      isError: true,
      data: 3,
      error: new Error('Network down'),
      refetch: () => Promise.resolve(),
    } as unknown as UseQueryResult<number>;
    render(
      <MemoryRouter>
        <TaskCard
          title="Work to grade"
          query={query}
          summarize={(waiting) => ({
            tone: 'warn',
            status: `${String(waiting)} waiting`,
            headline: `${String(waiting)} submissions to grade`,
            action: { label: 'Open grading', to: '/grading' },
          })}
        />
      </MemoryRouter>,
    );
    expect(screen.getByText('3 submissions to grade')).toBeInTheDocument();
    expect(screen.queryByText('Could not load')).not.toBeInTheDocument();
  });
});
