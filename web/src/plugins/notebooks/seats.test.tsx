import { screen, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { HttpResponse, http } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { ShellNav } from '../../api/client';
import { serveApi } from '../../mocks/handlers';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import type { NotebookPage } from './api';
import type { NotebookSeat } from './SeatPanel';

const lab = '0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a51';
const path = `/notebooks/${lab}`;
const first = '0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a61';
const second = '0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a62';

const studentNav: ShellNav = {
  person: { display_name: 'Aarav Sharma', roles: ['Student'] },
  sections: [{ title: 'Learn', entries: [{ plugin: 'notebooks', path: '/notebooks', label: 'Notebooks' }] }],
};

const page: NotebookPage = {
  title: 'Image classifier',
  runs_in: 'browser',
  server: null,
  browser_ready: true,
  datasets_too_large: false,
  address: `/api/notebooks/lite/${lab}/lab/index.html?notebook=lab.ipynb`,
  notebook_file: 'lab.ipynb',
  grading_assignment: null,
  runtime: {
    lab_allows: 'browser',
    machines: [
      { kind: 'browser', name: 'CPU (runs in your browser)', detail: 'Nothing to install.', gpu_gb: null, free: null, open: true, closed_because: null },
    ],
    minutes_left: 30,
    minutes_per_day: 30,
  },
  objective: 'Train a small classifier.',
  steps: [],
  sections: [
    { experiment: first, heading: 'Experiment 1: Load data', aim: 'Read the images.', instructions: 'Use the datasets folder.', gpu: false },
    { experiment: second, heading: 'Experiment 2: Train', aim: 'Fit the model.', instructions: '', gpu: true },
  ],
  starter_notebook: null,
  gpu_follows_turns: true,
};

function seat(changes: Partial<NotebookSeat>): NotebookSeat {
  return {
    phase: 'none',
    starts_at: null,
    ends_at: null,
    lab_ends_at: '2026-12-16T12:00:00Z',
    gpu_gb: null,
    notice_minutes: 5,
    editable: true,
    switched: null,
    stopped: null,
    message: null,
    practice_requests: '/planner/practice',
    ...changes,
  };
}

function serveSeat(answer: NotebookSeat) {
  return http.post(`*/api/notebooks/labs/${lab}/seat`, () => HttpResponse.json(answer));
}

describe('lab notebook with GPU seats', () => {
  beforeEach(() => {
    window.localStorage.clear();
    server.use(
      serveApi(`/api/notebooks/labs/${lab}`, page),
      http.post(`*/api/notebooks/labs/${lab}/start`, () => HttpResponse.json(page)),
      serveApi('/api/chat/notebook-ai/help', {
        help: 'full',
        actions: ['explain', 'hint', 'write_code', 'check', 'fix_error'],
        mark_ai_cells: true,
      }),
      serveApi(`/api/notebooks/labs/${lab}/versions`, {
        lab_title: 'Image classifier',
        student_name: null,
        keeps: 20,
        largest_bytes: 20971520,
        versions: [],
      }),
    );
  });

  it('lays_out_instructions_left_notebook_middle_and_ai_right', async () => {
    let asked: string | null = null;
    server.use(
      serveSeat(seat({})),
      http.get('*/api/chat/notebook-ai/help', ({ request }) => {
        asked = new URL(request.url).searchParams.get('experiment');
        return HttpResponse.json({ help: 'full', actions: ['explain'], mark_ai_cells: true });
      }),
    );
    vi.stubGlobal('innerWidth', 1440);
    renderStudio({ plugins, nav: studentNav, path });

    const instructions = await screen.findByRole('complementary', { name: 'Instructions' });
    expect(within(instructions).getByText('Experiment 1: Load data')).toBeInTheDocument();
    expect(within(instructions).getByText('Experiment 2: Train')).toBeInTheDocument();
    expect(await screen.findByTitle('Notebook for Image classifier')).toBeInTheDocument();
    expect(screen.getByRole('complementary', { name: 'AI helper' })).toBeInTheDocument();
    await userEvent.click(within(instructions).getByRole('button', { name: /Experiment 2: Train/ }));
    await vi.waitFor(() => {
      expect(asked).toBe(second);
    });
  });

  it('shows_messages_from_the_mentor_on_the_lab_page', async () => {
    server.use(
      serveSeat(seat({})),
      serveApi('/api/planner/messages', {
        messages: [
          {
            id: '0190c4a2-9999-7000-8000-000000000001',
            reservationId: '0190c4a2-9999-7000-8000-000000000002',
            studentId: '0190c4a2-9999-7000-8000-000000000003',
            senderId: '0190c4a2-9999-7000-8000-000000000004',
            title: 'Image classifier',
            body: 'Restart the kernel, then run the first cell.',
            sentAt: '2026-12-16T10:00:00Z',
          },
        ],
      }),
    );
    renderStudio({ plugins, nav: studentNav, path });

    const messages = await screen.findByRole('region', { name: 'Messages from your mentor' });
    expect(within(messages).getByText(/Restart the kernel, then run the first cell./)).toBeInTheDocument();
  });

  it('gives_notice_before_a_gpu_turn', async () => {
    server.use(serveSeat(seat({ phase: 'notified', starts_at: '2026-12-16T10:05:00Z', ends_at: '2026-12-16T10:35:00Z' })));
    renderStudio({ plugins, nav: studentNav, path });

    const panel = await screen.findByRole('region', { name: 'GPU seat' });
    expect(within(panel).getByText(/Your GPU turn starts at/)).toBeInTheDocument();
    expect(within(panel).getByText(/files are kept and variables are cleared/)).toBeInTheDocument();
    expect(within(panel).getByRole('link', { name: 'Send a practice request' })).toHaveAttribute('href', '/planner/practice');
  });

  it('gives_the_seat_back_when_finished_early', async () => {
    let gaveBack = false;
    server.use(
      serveSeat(seat({ phase: 'active', starts_at: '2026-12-16T10:00:00Z', ends_at: '2026-12-16T10:30:00Z', gpu_gb: 6 })),
      http.post(`*/api/notebooks/labs/${lab}/seat/give-back`, () => {
        gaveBack = true;
        return HttpResponse.json(seat({ phase: 'none' }));
      }),
    );
    renderStudio({ plugins, nav: studentNav, path });

    await userEvent.click(await screen.findByRole('button', { name: 'Give my seat back' }));

    expect(gaveBack).toBe(true);
    expect(await screen.findByText(/Your seat went to the next student waiting/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Give my seat back' })).not.toBeInTheDocument();
  });

  it('says_plainly_when_only_this_students_notebook_was_stopped', async () => {
    server.use(
      serveSeat(
        seat({
          phase: 'active',
          stopped: 'memory_exceeded',
          message: 'Your code used more GPU memory than your seat holds, so only your notebook was stopped.',
        }),
      ),
    );
    renderStudio({ plugins, nav: studentNav, path });

    expect(await screen.findByRole('alert')).toHaveTextContent('only your notebook was stopped');
  });
});
