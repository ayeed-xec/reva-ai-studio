import { screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { cleanup, fireEvent, within } from '@testing-library/react';
import { HttpResponse, http } from 'msw';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import type { ShellNav } from '../../api/client';
import { failApi, serveApi } from '../../mocks/handlers';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import type { Machine, NotebookPage, RuntimeOffer } from './api';

const lab = '0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a01';
const path = `/notebooks/${lab}`;

const studentNav: ShellNav = {
  person: { display_name: 'Aarav Sharma', roles: ['Student'] },
  sections: [
    {
      title: 'Learn',
      entries: [
        { plugin: 'labs', path: '/labs', label: 'Labs' },
        { plugin: 'notebooks', path: '/notebooks', label: 'Notebooks' },
      ],
    },
  ],
};

const BROWSER_ONLY = 'Your faculty set this lab to run in your browser.';

function machine(changes: Partial<Machine> & Pick<Machine, 'kind' | 'name'>): Machine {
  return { detail: 'A machine.', gpu_gb: null, free: null, open: true, closed_because: null, ...changes };
}

const browserOnly: RuntimeOffer = {
  lab_allows: 'browser',
  machines: [
    machine({ kind: 'browser', name: 'CPU (runs in your browser)', detail: 'Nothing to install.' }),
    machine({ kind: 'cpu_server', name: 'CPU server', open: false, closed_because: BROWSER_ONLY }),
    machine({ kind: 'gpu', name: 'GPU', open: false, closed_because: BROWSER_ONLY }),
  ],
  minutes_left: 30,
  minutes_per_day: 30,
};

const studentsChoose: RuntimeOffer = {
  lab_allows: 'either',
  machines: [
    machine({ kind: 'browser', name: 'CPU (runs in your browser)', detail: 'Nothing to install.' }),
    machine({ kind: 'cpu_server', name: 'CPU server', detail: '4 GB memory on a REVA server.' }),
    machine({ kind: 'gpu', name: 'GPU mig-3g.48gb', detail: '48 GB GPU memory, a class share.', gpu_gb: 48, free: true }),
    machine({
      kind: 'gpu',
      name: 'GPU a100-80gb',
      detail: '80 GB GPU memory, a class share.',
      gpu_gb: 80,
      free: false,
      open: false,
      closed_because: 'Every share of this size is busy right now. Try again in a few minutes.',
    }),
  ],
  minutes_left: 12,
  minutes_per_day: 30,
};

const yearOne: NotebookPage = {
  title: 'Arrays with NumPy',
  runs_in: 'browser',
  server: null,
  browser_ready: true,
  datasets_too_large: false,
  address: `/api/notebooks/lite/${lab}/lab/index.html?notebook=intro.ipynb`,
  notebook_file: 'intro.ipynb',
  grading_assignment: '0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a21',
  runtime: browserOnly,
  objective: 'Use NumPy arrays to summarise sensor readings.',
  steps: ['Load the readings.', 'Find the mean temperature.'],
};

const transformers: NotebookPage = {
  ...yearOne,
  title: 'Fine-tuning a small transformer',
  runs_in: 'server',
  server: 'stopped',
  address: 'https://notebooks.example.org/jupyter/user/0190a1b2/lab/tree/labs/x',
  grading_assignment: null,
  runtime: {
    ...browserOnly,
    lab_allows: 'server',
    machines: [
      machine({ kind: 'browser', name: 'CPU (runs in your browser)', open: false, closed_because: 'Your faculty set this lab to run on a CPU server.' }),
      machine({ kind: 'cpu_server', name: 'CPU server', detail: '2 GB memory on a REVA server.' }),
    ],
  },
};

const grading = {
  assignment: {
    assignment_id: '0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a21',
    lab_id: lab,
    batch_id: '0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a41',
    due_at: '2026-12-20T18:29:00Z',
    title: 'Arrays with NumPy',
    time_limit_seconds: 600,
    points_possible: 10,
    released_at: '2026-12-01T00:00:00Z',
  },
  extension: null,
  submissions: [
    {
      id: '0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a31',
      submitted_at: '2026-12-05T10:00:00Z',
      late: false,
      state: 'graded',
      detail: null,
      score: { points: 7, points_possible: 10 },
      has_executed_notebook: true,
    },
  ],
  result: {
    submission_id: '0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a31',
    checks: [],
    feedback: {
      first_failing_check: {
        position: 3,
        name: 'mean temperature',
        message: 'expected 21.5',
        hint: 'Use the temperature column only.',
        text: 'Check 3, mean temperature: expected 21.5',
      },
      crash: null,
    },
    adjustments: [],
  },
};

const jargon = /\b(hub|kernel|token|jupyterlite|spec)\b/i;

function serveStart(page: NotebookPage) {
  return http.post(`*/api/notebooks/labs/${lab}/start`, () => HttpResponse.json(page));
}

describe('notebook', () => {
  beforeEach(() => {
    window.localStorage.clear();
    vi.stubGlobal('innerWidth', 1440);
    server.use(
      serveApi(`/api/grading/my/assignments/${grading.assignment.assignment_id}`, grading),
      serveApi(`/api/notebooks/labs/${lab}/versions`, {
        lab_title: 'Arrays with NumPy',
        student_name: null,
        keeps: 20,
        largest_bytes: 20971520,
        versions: [],
      }),
    );
  });

  it('opens_a_browser_lab_with_one_start_and_shows_how_to_ask_the_model', async () => {
    server.use(serveApi(`/api/notebooks/labs/${lab}`, yearOne), serveStart(yearOne));
    renderStudio({ plugins, nav: studentNav, path });

    expect(await screen.findByRole('heading', { name: 'Arrays with NumPy' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Submit my work' })).toBeDisabled();

    const frame = await screen.findByTitle('Notebook for Arrays with NumPy');
    expect(frame).toHaveAttribute('src', yearOne.address);
    expect(screen.queryByRole('button', { name: 'Save' })).not.toBeInTheDocument();
    expect(screen.getAllByRole('status').some((item) => /Preparing your notebook|Starting Python/.test(item.textContent))).toBe(true);
    await userEvent.click(screen.getByRole('button', { name: 'More notebook actions' }));
    expect(screen.getByRole('menuitem', { name: 'Upload a file instead' })).toHaveAttribute(
      'href',
      '/grading/assignments/0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a21',
    );
    await userEvent.click(screen.getByRole('menuitem', { name: 'Use AI in your code' }));
    expect(screen.getByText(/from reva import ask/)).toBeInTheDocument();
    expect(document.body.textContent).not.toMatch(jargon);
  });

  it('offers_to_open_a_notebook_again_when_it_is_slow_to_start', async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    try {
      server.use(serveApi(`/api/notebooks/labs/${lab}`, yearOne), serveStart(yearOne));
      renderStudio({ plugins, nav: studentNav, path });
      const first = await screen.findByTitle('Notebook for Arrays with NumPy');
      expect(screen.queryByRole('button', { name: 'Open it again' })).not.toBeInTheDocument();

      await vi.advanceTimersByTimeAsync(26_000);
      fireEvent.click(await screen.findByRole('button', { name: 'Open it again' }));

      expect(screen.getByTitle('Notebook for Arrays with NumPy')).not.toBe(first);
      expect(screen.queryByRole('button', { name: 'Open it again' })).not.toBeInTheDocument();
    } finally {
      vi.useRealTimers();
    }
  });

  it('says_plainly_when_browser_notebooks_are_not_set_up', async () => {
    server.use(serveApi(`/api/notebooks/labs/${lab}`, { ...yearOne, browser_ready: false }));
    renderStudio({ plugins, nav: studentNav, path });

    expect(await screen.findByText('Notebooks are not set up on this server yet')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Start' })).not.toBeInTheDocument();
  });

  it('says_a_lab_whose_datasets_are_too_large_needs_a_server_notebook', async () => {
    server.use(serveApi(`/api/notebooks/labs/${lab}`, { ...yearOne, datasets_too_large: true }), serveStart(yearOne));
    renderStudio({ plugins, nav: studentNav, path });

    expect(await screen.findByText(/needs a REVA server notebook; ask your faculty/)).toBeInTheDocument();
    expect(document.body.textContent).not.toMatch(jargon);
  });

  it('explains_a_server_that_did_not_start_in_one_sentence', async () => {
    server.use(
      serveApi(`/api/notebooks/labs/${lab}`, transformers),
      failApi(
        `/api/notebooks/labs/${lab}/start`,
        502,
        'Your notebook could not start. Try again; if it keeps failing, tell your faculty.',
        'post',
      ),
    );
    renderStudio({ plugins, nav: studentNav, path });

    await userEvent.click(await screen.findByRole('button', { name: 'Start' }));

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'Your notebook could not start. Try again; if it keeps failing, tell your faculty.',
    );
    expect(screen.queryByText(/from reva import ask/)).not.toBeInTheDocument();
  });

  it(
    'says_the_work_is_saved_when_the_server_stopped_after_sitting_idle',
    async () => {
      let state: NotebookPage['server'] = 'running';
      server.use(
        http.get(`*/api/notebooks/labs/${lab}`, () => HttpResponse.json({ ...transformers, server: state })),
        serveStart({ ...transformers, server: 'running' }),
      );
      renderStudio({ plugins, nav: studentNav, path });

      await userEvent.click(await screen.findByRole('button', { name: 'Start' }));
      expect(await screen.findByRole('link', { name: 'Open my notebook' })).toHaveAttribute('target', '_blank');
      state = 'stopped';

      expect(
        await screen.findByText('Your notebook stopped after 30 minutes of no activity', {}, { timeout: 8000 }),
      ).toBeInTheDocument();
      expect(screen.getByText('Your work is saved. Press Start to open it again.')).toBeInTheDocument();
      expect(document.body.textContent).not.toMatch(jargon);
    },
    12000,
  );

  it('submits_the_saved_notebook_through_grading_without_a_download', async () => {
    let submitted: unknown = null;
    server.use(
      serveApi(`/api/notebooks/labs/${lab}`, yearOne),
      serveStart(yearOne),
      http.post(`*/api/grading/my/assignments/${yearOne.grading_assignment ?? ''}/submissions`, async ({ request }) => {
        submitted = await request.json();
        return HttpResponse.json({ id: '0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a31', state: 'queued' }, { status: 201 });
      }),
    );
    const saved: string[] = [];
    renderStudio({ plugins, nav: studentNav, path });
    const frame = await screen.findByTitle<HTMLIFrameElement>('Notebook for Arrays with NumPy');
    Object.assign(frame.contentWindow ?? {}, {
      jupyterapp: {
        commands: {
          execute: (command: string) => {
            saved.push(command);
            return Promise.resolve();
          },
        },
        shell: { currentWidget: { sessionContext: { session: { kernel: { status: 'idle' } } } } },
        serviceManager: {
          contents: {
            get: () => Promise.resolve({ content: { cells: [{ cell_type: 'code', source: 'x = 1' }], nbformat: 4 } }),
            save: () => Promise.resolve(),
          },
        },
      },
    });
    fireEvent.load(frame);

    expect(await screen.findByText('Python 3')).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'Submit my work' }));

    expect(await screen.findByText(/Submitted your saved notebook for Arrays with NumPy/)).toBeInTheDocument();
    expect(saved).toContain('docmanager:save-all');
    expect(submitted).toEqual({ cells: [{ cell_type: 'code', source: 'x = 1' }], nbformat: 4 });
    expect(document.body.textContent).not.toMatch(jargon);
  });

  it('lists_every_machine_with_its_reason_and_remembers_the_choice_for_the_lab', async () => {
    const asked: unknown[] = [];
    server.use(
      serveApi(`/api/notebooks/labs/${lab}`, { ...yearOne, runtime: studentsChoose }),
      http.post(`*/api/notebooks/labs/${lab}/start`, async ({ request }) => {
        asked.push(await request.json());
        return HttpResponse.json({ ...yearOne, runs_in: 'server', server: 'starting', runtime: studentsChoose });
      }),
    );
    renderStudio({ plugins, nav: studentNav, path });

    await userEvent.click(await screen.findByRole('button', { name: 'Machine: CPU' }));
    const dialog = screen.getByRole('dialog', { name: 'Change machine' });
    expect(within(dialog).getByRole('radio', { name: 'CPU (runs in your browser)' })).toBeChecked();
    expect(within(dialog).getByRole('radio', { name: 'CPU server' })).toHaveAccessibleDescription(
      '4 GB memory on a REVA server.',
    );
    const busy = within(dialog).getByRole('radio', { name: 'GPU a100-80gb' });
    expect(busy).toBeDisabled();
    expect(busy).toHaveAccessibleDescription(
      '80 GB GPU memory, a class share. Every share of this size is busy right now. Try again in a few minutes.',
    );
    expect(within(dialog).getByText('Free now')).toBeInTheDocument();
    expect(within(dialog).getByText('12 of 30 GPU minutes left today. They reset at midnight.')).toBeInTheDocument();
    await userEvent.click(within(dialog).getByRole('radio', { name: 'GPU mig-3g.48gb' }));
    await userEvent.click(within(dialog).getByRole('button', { name: 'Use this machine' }));
    await userEvent.click(screen.getByRole('button', { name: 'Start' }));

    expect(asked).toEqual([{ runtime: 'gpu', gpu_gb: 48 }]);
    cleanup();
    renderStudio({ plugins, nav: studentNav, path });
    expect(await screen.findByRole('button', { name: 'Machine: GPU, 48 GB' })).toBeInTheDocument();
  });

  it('keeps_the_lab_setting_and_says_why_other_machines_are_closed', async () => {
    let asked: unknown = null;
    window.localStorage.setItem(`reva.notebook.machine.${lab}`, JSON.stringify({ kind: 'gpu', gpu_gb: 48 }));
    server.use(
      serveApi(`/api/notebooks/labs/${lab}`, yearOne),
      http.post(`*/api/notebooks/labs/${lab}/start`, async ({ request }) => {
        asked = await request.json();
        return HttpResponse.json(yearOne);
      }),
    );
    renderStudio({ plugins, nav: studentNav, path });

    await userEvent.click(await screen.findByRole('button', { name: 'Machine: CPU' }));
    const dialog = screen.getByRole('dialog', { name: 'Change machine' });
    for (const name of ['CPU server', 'GPU']) {
      const closed = within(dialog).getByRole('radio', { name });
      expect(closed).toBeDisabled();
      expect(closed).toHaveAccessibleDescription(`A machine. ${BROWSER_ONLY}`);
    }
    await userEvent.click(within(dialog).getByRole('button', { name: 'Cancel' }));

    expect(asked).toEqual({});
  });

  it('sends_only_the_cell_and_its_error_when_asking_the_class_model', async () => {
    let asked: unknown = null;
    let calls = 0;
    server.use(
      serveApi(`/api/notebooks/labs/${lab}`, yearOne),
      serveStart(yearOne),
      serveApi('/api/chat/models', { models: [{ id: 'class-small', tier: 'student', vision: false }], embedding_models: [] }),
      http.post('*/api/chat/completions', async ({ request }) => {
        calls += 1;
        asked = await request.json();
        return new HttpResponse(
          'event: token\ndata: {"text":"Look at the second line."}\n\nevent: done\ndata: {"reason":"stop","prompt_tokens":40,"completion_tokens":6}\n\n',
          { headers: { 'content-type': 'text/event-stream' } },
        );
      }),
    );
    renderStudio({ plugins, nav: studentNav, path });
    const frame = await screen.findByTitle<HTMLIFrameElement>('Notebook for Arrays with NumPy');
    fireEvent.load(frame);

    const traceback = ['\u001b[0;31mTypeError\u001b[0m Traceback', "TypeError: unsupported operand type(s) for /: 'float' and 'method'"];
    window.dispatchEvent(
      new MessageEvent('message', {
        origin: window.location.origin,
        source: frame.contentWindow,
        data: {
          type: 'reva-ask',
          mode: 'hint',
          source: 'readings.mean() / readings.count',
          error: { ename: 'TypeError', evalue: 'unsupported operand', traceback },
          checks: 'def test_hidden(): pass',
        },
      }),
    );

    expect(await screen.findByText('Look at the second line.')).toBeInTheDocument();
    expect(screen.getByRole('tab', { name: 'Ask AI' })).toHaveAttribute('aria-selected', 'true');
    await userEvent.click(screen.getByRole('tab', { name: 'Lab' }));
    await userEvent.click(screen.getByRole('tab', { name: 'Ask AI' }));
    expect(screen.getByText('Look at the second line.')).toBeInTheDocument();
    expect(calls).toBe(1);
    const body = asked as { model: string; messages: { role: string; content: string }[] };
    expect(Object.keys(body).sort()).toEqual(['messages', 'model']);
    expect(body.model).toBe('class-small');
    expect(body.messages).toHaveLength(1);
    const [message] = body.messages;
    expect(message?.role).toBe('user');
    expect(message?.content).toContain('readings.mean() / readings.count');
    expect(message?.content).toContain("TypeError: unsupported operand type(s) for /: 'float' and 'method'");
    expect(message?.content).toContain('Do not give me the answer');
    expect(message?.content).not.toMatch(/test_hidden|checks\.py|solution\.ipynb/);
    expect(message?.content).not.toContain('\u001b');
  });

  it('ignores_ask_messages_that_do_not_come_from_the_notebook', async () => {
    server.use(serveApi(`/api/notebooks/labs/${lab}`, yearOne), serveStart(yearOne));
    renderStudio({ plugins, nav: studentNav, path });
    fireEvent.load(await screen.findByTitle('Notebook for Arrays with NumPy'));

    window.dispatchEvent(
      new MessageEvent('message', {
        origin: window.location.origin,
        source: window,
        data: { type: 'reva-ask', mode: 'explain', source: 'x', error: { ename: 'E', evalue: 'v', traceback: [] } },
      }),
    );

    expect(screen.getByRole('tab', { name: 'Lab' })).toHaveAttribute('aria-selected', 'true');
  });

  it('shows_the_lab_objective_steps_due_date_points_and_latest_result', async () => {
    server.use(serveApi(`/api/notebooks/labs/${lab}`, yearOne));
    renderStudio({ plugins, nav: studentNav, path });

    const about = await screen.findByRole('region', { name: 'About this lab' });
    expect(within(about).getByText('Use NumPy arrays to summarise sensor readings.')).toBeInTheDocument();
    expect(within(about).getAllByRole('listitem').map((item) => item.textContent)).toEqual([
      'Load the readings.',
      'Find the mean temperature.',
    ]);
    expect(await within(about).findByText('7 of 10 points')).toBeInTheDocument();
    expect(within(about).getByText('Points').nextSibling).toHaveTextContent('10');
    expect(within(about).getByText('Due').nextSibling).toHaveTextContent(/2026/);
    expect(within(about).getByText('Check 3, mean temperature: expected 21.5')).toBeInTheDocument();
    expect(within(about).getByText('Hint: Use the temperature column only.')).toBeInTheDocument();
  });

  it('lists_the_datasets_with_their_paths_and_previews_a_csv', async () => {
    const user = userEvent.setup();
    server.use(
      serveApi(`/api/notebooks/labs/${lab}`, yearOne),
      serveStart(yearOne),
      http.get(`*/api/notebooks/lite/${lab}/api/contents/datasets/all.json`, () =>
        HttpResponse.json({ content: [{ path: 'datasets/maintenance', type: 'directory', size: null }] }),
      ),
      http.get(`*/api/notebooks/lite/${lab}/api/contents/datasets/maintenance/all.json`, () =>
        HttpResponse.json({ content: [{ path: 'datasets/maintenance/readings.csv', type: 'file', size: 2048 }] }),
      ),
      http.get(`*/api/notebooks/lite/${lab}/files/datasets/maintenance/readings.csv`, () =>
        HttpResponse.text('machine,temperature\n"M-1, north",21.5\nM-2,22.0\n'),
      ),
    );
    renderStudio({ plugins, nav: studentNav, path });
    await user.click(await screen.findByRole('tab', { name: 'Data' }));

    expect(await screen.findByText('datasets/maintenance/readings.csv')).toBeInTheDocument();
    expect(screen.getByText('2 KB')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Copy the path datasets/maintenance/readings.csv' }));
    expect(await navigator.clipboard.readText()).toBe('datasets/maintenance/readings.csv');
    await user.click(screen.getByRole('button', { name: 'Preview datasets/maintenance/readings.csv' }));

    const table = await screen.findByRole('table', { name: 'First rows of datasets/maintenance/readings.csv' });
    expect(within(table).getAllByRole('columnheader').map((cell) => cell.textContent)).toEqual(['machine', 'temperature']);
    expect(within(table).getAllByRole('cell').map((cell) => cell.textContent)).toEqual(['M-1, north', '21.5', 'M-2', '22.0']);
  });
});
