import userEvent from '@testing-library/user-event';
import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it } from 'vitest';
import type { ShellNav } from '../../api/client';
import { serveApi } from '../../mocks/handlers';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import type { KaggleAccount, KaggleImport, KaggleRun } from './api';

const GIB = 1024 ** 3;
const lab = '0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a01';
const importId = '0193a1c4-5b6e-7c00-8d00-00000000ka01';
const runId = '0193a1c4-5b6e-7c00-8d00-00000000ka02';

const nav: ShellNav = {
  person: { display_name: 'Diya Patel', roles: ['Student'] },
  sections: [{ title: 'Learn', entries: [{ plugin: 'datasets', path: '/datasets', label: 'Datasets' }] }],
};

const labNav: ShellNav = {
  person: { display_name: 'Diya Patel', roles: ['Student'] },
  sections: [{ title: 'Learn', entries: [{ plugin: 'notebooks', path: '/notebooks', label: 'Notebooks' }] }],
};

const emptyList = {
  datasets: [],
  storage: { used_bytes: 0, limit_bytes: 2 * GIB, base_gib: 2, extra_gib: 0, max_file_bytes: 2 * GIB, requests: [] },
};

const notConnected: KaggleAccount = {
  state: 'not_connected',
  username: null,
  connected_at: null,
  import_on: true,
  gpu_runs: true,
};

const connected: KaggleAccount = { ...notConnected, state: 'connected', username: 'diyapatel', connected_at: '2026-12-02T09:00:00Z' };

function person(permissions: string[]) {
  return serveApi('/api/auth/me', {
    id: '0190c4a2-3333-7000-8000-000000000003',
    display_name: 'Diya Patel',
    roles: ['Student'],
    permissions,
    everywhere: permissions,
    labs: [],
    batches: [],
  });
}

function kaggleImport(changes: Partial<KaggleImport>): KaggleImport {
  return {
    id: importId,
    reference: 'uciml/iris',
    title: 'Iris Species',
    licence: 'CC0: Public Domain',
    bytes: 3000,
    received_bytes: 0,
    status: 'waiting',
    message: null,
    dataset_id: null,
    notebook_path: null,
    url: 'https://www.kaggle.com/datasets/uciml/iris',
    created_at: '2026-12-02T09:05:00Z',
    ...changes,
  };
}

function datasetsPage() {
  return [
    serveApi('/api/datasets/datasets', emptyList),
    serveApi('/api/datasets/onedrive', { state: 'off', drive_owner: null, connected_at: null }),
  ];
}

describe('kaggle on the datasets page', () => {
  it('connects_by_pasting_kaggle_json_and_never_shows_the_key_again', async () => {
    let account = notConnected;
    let asked: unknown;
    server.use(
      person(['datasets.use', 'kaggle.use']),
      ...datasetsPage(),
      http.get('*/api/kaggle/account', () => HttpResponse.json(account)),
      http.put('*/api/kaggle/account', async ({ request }) => {
        asked = await request.json();
        account = connected;
        return HttpResponse.json(connected);
      }),
      serveApi('/api/kaggle/imports', { imports: [] }),
    );
    const { user } = renderStudio({ plugins, nav, path: '/datasets' });

    await user.click(await screen.findByText('Connect your Kaggle account'));
    const pasted = await screen.findByLabelText('Paste kaggle.json');
    await user.click(pasted);
    await user.paste('{"username":"diyapatel","key":"0123456789abcdef"}');
    expect(screen.queryByLabelText('API key')).not.toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Connect Kaggle' }));

    expect(await screen.findByText(/Connected as diyapatel/)).toBeInTheDocument();
    expect(asked).toEqual({ username: 'diyapatel', key: '0123456789abcdef' });
    expect(document.body.textContent).not.toContain('0123456789abcdef');
    expect(screen.getByRole('button', { name: 'Disconnect Kaggle' })).toBeInTheDocument();
  });

  it('searches_kaggle_and_imports_a_dataset_into_my_notebook', async () => {
    let asked: unknown;
    server.use(
      person(['datasets.use', 'kaggle.use']),
      ...datasetsPage(),
      serveApi('/api/kaggle/account', connected),
      serveApi('/api/kaggle/datasets', {
        left_bytes: 2 * GIB,
        datasets: [
          {
            reference: 'uciml/iris',
            title: 'Iris Species',
            subtitle: 'Classify iris plants',
            bytes: 3000,
            licence: 'CC0: Public Domain',
            url: 'https://www.kaggle.com/datasets/uciml/iris',
            updated: null,
            downloads: 1000,
            fits: true,
          },
          {
            reference: 'someone/huge-images',
            title: 'Huge images',
            subtitle: null,
            bytes: 50 * GIB,
            licence: null,
            url: 'https://www.kaggle.com/datasets/someone/huge-images',
            updated: null,
            downloads: null,
            fits: false,
          },
        ],
      }),
      serveApi('/api/kaggle/imports', { imports: [] }),
      http.post('*/api/kaggle/imports', async ({ request }) => {
        asked = await request.json();
        return HttpResponse.json(kaggleImport({}), { status: 202 });
      }),
    );
    const { user } = renderStudio({ plugins, nav, path: '/datasets' });

    await user.type(await screen.findByLabelText('Search Kaggle datasets'), 'iris');
    await user.click(within(screen.getByRole('main')).getByRole('button', { name: 'Search' }));
    const found = await screen.findByRole('table', { name: /Kaggle datasets for iris/ });
    expect(found).toHaveTextContent('CC0: Public Domain');
    expect(found).toHaveTextContent('Too large for your storage');
    await user.click(within(found).getByRole('button', { name: 'Import Iris Species to my datasets' }));

    expect(await screen.findByText(/Importing Iris Species/)).toBeInTheDocument();
    expect(asked).toEqual({ reference: 'uciml/iris', add_to_notebook: true });
  });

  it('shows_import_progress_and_a_plain_reason_when_kaggle_refuses', async () => {
    server.use(
      person(['datasets.use', 'kaggle.use']),
      ...datasetsPage(),
      serveApi('/api/kaggle/account', connected),
      serveApi('/api/kaggle/imports', {
        imports: [
          kaggleImport({ status: 'downloading', bytes: 4000, received_bytes: 1000 }),
          kaggleImport({
            id: '0193a1c4-5b6e-7c00-8d00-00000000ka03',
            reference: 'kaggle/competition-rules',
            title: 'Competition data',
            status: 'failed',
            message:
              'Kaggle refused this: You must accept the rules. If the dataset asks you to accept its rules or licence, open it on kaggle.com, accept, then try again.',
          }),
        ],
      }),
    );
    renderStudio({ plugins, nav, path: '/datasets' });

    const imports = await screen.findByRole('table', { name: 'Your Kaggle imports' });
    expect(imports).toHaveTextContent('Downloading');
    expect(imports).toHaveTextContent('25%');
    expect(imports).toHaveTextContent('Did not finish');
    expect(imports).toHaveTextContent(/accept its rules or licence/);
  });

  it('says_so_when_the_administrator_turned_import_off', async () => {
    server.use(
      person(['datasets.use', 'kaggle.use']),
      ...datasetsPage(),
      serveApi('/api/kaggle/account', { ...connected, import_on: false }),
      serveApi('/api/kaggle/imports', { imports: [] }),
    );
    renderStudio({ plugins, nav, path: '/datasets' });

    expect(await screen.findByText('Your administrator has turned off Kaggle import.')).toBeInTheDocument();
    expect(screen.queryByLabelText('Search Kaggle datasets')).not.toBeInTheDocument();
  });

  it('says_kaggle_is_not_switched_on_when_the_plugin_is_off', async () => {
    server.use(
      person(['datasets.use', 'kaggle.use']),
      ...datasetsPage(),
      http.get('*/api/kaggle/account', () => new HttpResponse(null, { status: 404 })),
    );
    renderStudio({ plugins, nav, path: '/datasets' });

    expect(await screen.findByText(/Kaggle is not switched on in this studio/)).toBeInTheDocument();
    expect(screen.queryByText('Kaggle could not be checked')).not.toBeInTheDocument();
  });

  it('stays_away_for_people_without_kaggle', async () => {
    server.use(person(['datasets.use']), ...datasetsPage());
    renderStudio({ plugins, nav, path: '/datasets' });

    await screen.findByRole('heading', { name: 'Datasets' });
    expect(screen.queryByRole('heading', { name: 'Import from Kaggle' })).not.toBeInTheDocument();
  });
});

const serverLab = {
  title: 'Lab 3: Iris Classifier',
  runs_in: 'server',
  server: 'stopped',
  browser_ready: true,
  datasets_too_large: false,
  address: 'https://notebooks.example.org/jupyter/user/0190a1b2/lab/tree/labs/x',
  notebook_file: 'lab.ipynb',
  grading_assignment: null,
  runtime: {
    lab_allows: 'server',
    machines: [
      {
        kind: 'cpu_server',
        name: 'CPU server',
        detail: '2 GB memory on a REVA server.',
        gpu_gb: null,
        free: null,
        open: true,
        closed_because: null,
      },
    ],
    minutes_left: 30,
    minutes_per_day: 30,
  },
  objective: null,
  steps: [],
};

function run(changes: Partial<KaggleRun>): KaggleRun {
  return {
    id: runId,
    lab_id: lab,
    lab_title: 'Lab 3: Iris Classifier',
    kernel: 'diyapatel/reva-lab-3-iris-classifier',
    url: 'https://www.kaggle.com/code/diyapatel/reva-lab-3-iris-classifier',
    version: 1,
    sources: ['uciml/iris'],
    gpu: true,
    internet: false,
    status: 'complete',
    failure: null,
    finished: true,
    output: { status: 'none', message: null, files: 0, bytes: 0, folder: null },
    created_at: '2026-12-02T09:10:00Z',
    ...changes,
  };
}

function notebookPage() {
  return [
    serveApi(`/api/notebooks/labs/${lab}`, serverLab),
    serveApi(`/api/notebooks/labs/${lab}/versions`, {
      lab_title: serverLab.title,
      student_name: null,
      keeps: 20,
      largest_bytes: 20971520,
      versions: [],
    }),
  ];
}

describe('kaggle gpu on the notebook page', () => {
  it('warns_about_quota_and_data_then_sends_the_notebook_with_the_chosen_dataset', async () => {
    let asked: unknown;
    server.use(
      person(['notebooks.open', 'kaggle.use', 'kaggle.gpu']),
      ...notebookPage(),
      serveApi('/api/kaggle/account', connected),
      serveApi('/api/kaggle/imports', { imports: [kaggleImport({ status: 'done' })] }),
      serveApi('/api/kaggle/runs', { runs: [] }),
      http.post('*/api/kaggle/runs', async ({ request }) => {
        asked = await request.json();
        return HttpResponse.json(run({ status: 'queued', finished: false }), { status: 201 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: labNav, path: `/notebooks/${lab}` });
    await userEvent.click(await screen.findByRole('button', { name: /^Machine:/ }));

    const panel = await screen.findByRole('region', { name: 'Run on Kaggle GPU' });
    expect(panel).toHaveTextContent(/your own Kaggle GPU quota/);
    expect(panel).toHaveTextContent(/outside the college/);
    const go = within(panel).getByRole('button', { name: 'Run on Kaggle GPU' });
    expect(go).toBeDisabled();
    await user.click(await within(panel).findByRole('checkbox', { name: 'Iris Species (uciml/iris)' }));
    await user.click(within(panel).getByRole('checkbox', { name: /I understand/ }));
    await user.click(go);

    expect(await screen.findByText(/Sent to Kaggle/)).toBeInTheDocument();
    expect(asked).toEqual({
      lab_id: lab,
      notebook: null,
      sources: [importId],
      gpu: true,
      internet: false,
      understood: true,
    });
  });

  it('links_a_finished_run_to_kaggle_and_pulls_its_output_back', async () => {
    let pulled = false;
    server.use(
      person(['notebooks.open', 'kaggle.use', 'kaggle.gpu']),
      ...notebookPage(),
      serveApi('/api/kaggle/account', connected),
      serveApi('/api/kaggle/imports', { imports: [] }),
      serveApi('/api/kaggle/runs', {
        runs: [
          run({}),
          run({
            id: '0193a1c4-5b6e-7c00-8d00-00000000ka04',
            version: 2,
            status: 'running',
            finished: false,
            output: {
              status: 'pulled',
              message: 'Put 2 files (1.2 KB) in kaggle-output/version-2 in your notebook.',
              files: 2,
              bytes: 1200,
              folder: 'kaggle-output/version-2',
            },
          }),
        ],
      }),
      http.post(`*/api/kaggle/runs/${runId}/output`, () => {
        pulled = true;
        return HttpResponse.json(run({ output: { status: 'waiting', message: null, files: 0, bytes: 0, folder: null } }), {
          status: 202,
        });
      }),
    );
    const { user } = renderStudio({ plugins, nav: labNav, path: `/notebooks/${lab}` });
    await userEvent.click(await screen.findByRole('button', { name: /^Machine:/ }));

    const runs = await screen.findByRole('table', { name: 'Your Kaggle runs of this notebook' });
    expect(within(runs).getAllByRole('link', { name: 'Open on Kaggle' })[0]).toHaveAttribute(
      'href',
      'https://www.kaggle.com/code/diyapatel/reva-lab-3-iris-classifier',
    );
    expect(runs).toHaveTextContent('Put 2 files (1.2 KB) in kaggle-output/version-2 in your notebook.');
    await user.click(within(runs).getByRole('button', { name: 'Pull output' }));

    expect(await screen.findByText(/Pulling the output from Kaggle/)).toBeInTheDocument();
    expect(pulled).toBe(true);
  });

  it('asks_to_connect_kaggle_first', async () => {
    server.use(
      person(['notebooks.open', 'kaggle.use', 'kaggle.gpu']),
      ...notebookPage(),
      serveApi('/api/kaggle/account', notConnected),
      serveApi('/api/kaggle/runs', { runs: [] }),
    );
    renderStudio({ plugins, nav: labNav, path: `/notebooks/${lab}` });
    await userEvent.click(await screen.findByRole('button', { name: /^Machine:/ }));

    expect(await screen.findByText(/connect your Kaggle account on the Datasets page/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Run on Kaggle GPU' })).not.toBeInTheDocument();
  });
});
