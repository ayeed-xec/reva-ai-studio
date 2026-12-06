import { screen } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { fireEvent, within } from '@testing-library/react';
import { HttpResponse, http } from 'msw';
import { beforeEach, describe, expect, it } from 'vitest';
import type { ShellNav } from '../../api/client';
import { failApi, serveApi } from '../../mocks/handlers';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import type { NotebookPage, RuntimeOffer } from './api';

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

const browserOnly: RuntimeOffer = {
  lab_allows: 'browser',
  gpu_open: false,
  gpu_closed_because: 'Your faculty set this lab to run in your browser.',
  minutes_left: 30,
  minutes_per_day: 30,
  sizes_gb: [],
};

const studentsChoose: RuntimeOffer = {
  lab_allows: 'either',
  gpu_open: true,
  gpu_closed_because: null,
  minutes_left: 30,
  minutes_per_day: 30,
  sizes_gb: [48],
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
};

const transformers: NotebookPage = {
  ...yearOne,
  title: 'Fine-tuning a small transformer',
  runs_in: 'server',
  server: 'stopped',
  address: 'https://notebooks.example.org/jupyter/user/0190a1b2/lab/tree/labs/x',
  grading_assignment: null,
  runtime: { ...browserOnly, lab_allows: 'gpu', gpu_open: true, gpu_closed_because: null, sizes_gb: [48] },
};

const jargon = /\b(hub|kernel|token|jupyterlite|spec)\b/i;

function serveStart(page: NotebookPage) {
  return http.post(`*/api/notebooks/labs/${lab}/start`, () => HttpResponse.json(page));
}

describe('notebook', () => {
  beforeEach(() => {
    server.use(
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
    expect(screen.getByText(/from reva import ask/)).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Submit my work' })).toHaveAttribute(
      'href',
      '/grading/assignments/0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a21',
    );
    await userEvent.click(screen.getByRole('button', { name: 'Start' }));

    const frame = await screen.findByTitle('Notebook for Arrays with NumPy');
    expect(frame).toHaveAttribute('src', yearOne.address);
    expect(screen.getByRole('button', { name: 'Save' })).toBeInTheDocument();
    expect(document.body.textContent).not.toMatch(jargon);
  });

  it('says_plainly_when_browser_notebooks_are_not_set_up', async () => {
    server.use(serveApi(`/api/notebooks/labs/${lab}`, { ...yearOne, browser_ready: false }));
    renderStudio({ plugins, nav: studentNav, path });

    expect(await screen.findByText('Notebooks are not set up on this server yet')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Start' })).not.toBeInTheDocument();
  });

  it('says_a_lab_whose_datasets_are_too_large_needs_a_server_notebook', async () => {
    server.use(serveApi(`/api/notebooks/labs/${lab}`, { ...yearOne, datasets_too_large: true }));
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
    await userEvent.click(await screen.findByRole('button', { name: 'Start' }));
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

    expect(await screen.findByText(/Python is ready/)).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Upload a file instead' })).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'Submit my work' }));

    expect(await screen.findByText(/Submitted your saved notebook for Arrays with NumPy/)).toBeInTheDocument();
    expect(saved).toContain('docmanager:save-all');
    expect(submitted).toEqual({ cells: [{ cell_type: 'code', source: 'x = 1' }], nbformat: 4 });
    expect(document.body.textContent).not.toMatch(jargon);
  });

  it('lets_a_student_choose_a_gpu_share_only_when_the_lab_allows_it', async () => {
    let asked: unknown = null;
    server.use(
      serveApi(`/api/notebooks/labs/${lab}`, { ...yearOne, runtime: studentsChoose }),
      http.post(`*/api/notebooks/labs/${lab}/start`, async ({ request }) => {
        asked = await request.json();
        return HttpResponse.json({ ...yearOne, runs_in: 'server', server: 'starting', runtime: studentsChoose });
      }),
    );
    renderStudio({ plugins, nav: studentNav, path });

    const picker = await screen.findByRole('group', { name: 'Where should this notebook run?' });
    expect(within(picker).getByRole('radio', { name: 'This browser (CPU)' })).toBeChecked();
    expect(within(picker).getByText('30 of 30 GPU minutes left today. They reset at midnight.')).toBeInTheDocument();
    await userEvent.click(within(picker).getByRole('radio', { name: 'GPU pool (48 GB class share)' }));
    await userEvent.click(screen.getByRole('button', { name: 'Start' }));

    expect(asked).toEqual({ runtime: 'gpu' });
  });

  it('greys_the_gpu_out_with_the_reason_when_it_is_closed', async () => {
    server.use(
      serveApi(`/api/notebooks/labs/${lab}`, {
        ...yearOne,
        runtime: { ...studentsChoose, gpu_open: false, gpu_closed_because: "GPU notebooks aren't set up yet." },
      }),
    );
    renderStudio({ plugins, nav: studentNav, path });

    const gpu = await screen.findByRole('radio', { name: 'GPU pool (48 GB class share)' });
    expect(gpu).toBeDisabled();
    expect(gpu).toHaveAccessibleDescription("GPU notebooks aren't set up yet.");
  });

  it('shows_no_picker_for_a_browser_only_lab', async () => {
    server.use(serveApi(`/api/notebooks/labs/${lab}`, yearOne));
    renderStudio({ plugins, nav: studentNav, path });

    expect(await screen.findByRole('button', { name: 'Start' })).toBeInTheDocument();
    expect(screen.queryByRole('group', { name: 'Where should this notebook run?' })).not.toBeInTheDocument();
  });
});
