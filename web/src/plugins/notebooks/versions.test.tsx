import { screen, within } from '@testing-library/react';
import { HttpResponse, http } from 'msw';
import { beforeEach, describe, expect, it } from 'vitest';
import type { ShellNav } from '../../api/client';
import { serveApi } from '../../mocks/handlers';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import type {
  NotebookPage,
  NotebookVersion,
  NotebookVersionComparison,
  NotebookVersionList,
  NotebookVersionPage,
  RestoredNotebookVersion,
} from './api';

const lab = '0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a01';
const student = '0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a77';

const studentNav: ShellNav = {
  person: { display_name: 'Aarav Sharma', roles: ['Student'] },
  sections: [{ title: 'Learn', entries: [{ plugin: 'notebooks', path: '/notebooks', label: 'Notebooks' }] }],
};

const teacherNav: ShellNav = {
  person: { display_name: 'Dr. Meera Rao', roles: ['Faculty'] },
  sections: [
    {
      title: 'Teaching',
      entries: [{ plugin: 'notebooks', path: '/notebooks/students', label: 'Student notebooks' }],
    },
  ],
};

const serverLab: NotebookPage = {
  title: 'Fine-tuning a small transformer',
  runs_in: 'server',
  server: 'stopped',
  browser_ready: true,
  datasets_too_large: false,
  address: 'https://notebooks.example.org/jupyter/user/0190a1b2/lab/tree/labs/x',
  notebook_file: 'finetune.ipynb',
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

const browserLab: NotebookPage = {
  ...serverLab,
  title: 'Arrays with NumPy',
  runs_in: 'browser',
  server: null,
  address: `/api/notebooks/lite/${lab}/lab/index.html?notebook=intro.ipynb`,
  notebook_file: 'intro.ipynb',
};

function version(id: string, kind: NotebookVersion['kind'], note: string, savedAt: string): NotebookVersion {
  return {
    id: `0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4b0${id}`,
    kind,
    automatic: kind !== 'manual',
    note,
    file_name: 'finetune.ipynb',
    bytes: 4096,
    saved_at: savedAt,
  };
}

const newest = version('3', 'manual', 'before trying a bigger learning rate', '2026-11-20T09:30:00Z');
const submitted = version('2', 'submitted', '', '2026-11-19T09:30:00Z');
const oldest = version('1', 'session_ended', '', '2026-11-18T09:30:00Z');

const list: NotebookVersionList = {
  lab_title: 'Fine-tuning a small transformer',
  student_name: null,
  keeps: 20,
  largest_bytes: 20971520,
  versions: [newest, submitted, oldest],
};

function nth(items: readonly HTMLElement[], index: number): HTMLElement {
  const item = items[index];
  if (item === undefined) {
    throw new Error(`there is no item ${String(index)}`);
  }
  return item;
}

const jargon = /\b(hub|kernel|token|jupyterlite|spec|blob|digest|snapshot)\b/i;

function serveLab(page: NotebookPage) {
  return [
    serveApi(`/api/notebooks/labs/${lab}`, page),
    serveApi(`/api/notebooks/labs/${lab}/versions`, list),
    http.post(`*/api/notebooks/labs/${lab}/start`, () => HttpResponse.json({ ...page, server: 'running' })),
  ];
}

describe('my notebooks', () => {
  it('lists_each_kept_notebook_with_open_and_compare', async () => {
    server.use(
      serveApi('/api/notebooks/mine', {
        notebooks: [
          {
            lab_id: lab,
            lab_title: 'Fine-tuning a small transformer',
            versions: 3,
            saved_at: '2026-11-20T09:30:00Z',
            latest_version: newest.id,
            previous_version: submitted.id,
          },
          {
            lab_id: student,
            lab_title: null,
            versions: 1,
            saved_at: '2026-11-01T09:30:00Z',
            latest_version: oldest.id,
            previous_version: null,
          },
        ],
      }),
    );
    renderStudio({ plugins, nav: studentNav, path: '/notebooks' });

    const table = await screen.findByRole('list', { name: 'Your notebooks' });
    expect(within(table).getByText('Fine-tuning a small transformer')).toBeInTheDocument();
    expect(within(table).getByText('3 versions')).toBeInTheDocument();
    expect(within(table).getByText('A lab that is closed now')).toBeInTheDocument();
    expect(within(table).getByRole('link', { name: 'Open Fine-tuning a small transformer' })).toHaveAttribute(
      'href',
      `/notebooks/${lab}`,
    );
    expect(
      within(table).getByRole('link', { name: 'Compare the last two saves of Fine-tuning a small transformer' }),
    ).toHaveAttribute('href', `/notebooks/${lab}/compare?older=${submitted.id}&newer=${newest.id}`);
    expect(within(table).getAllByRole('link')).toHaveLength(2);
  });

  it('points_to_the_labs_when_nothing_is_kept_yet', async () => {
    server.use(serveApi('/api/notebooks/mine', { notebooks: [] }));
    renderStudio({ plugins, nav: studentNav, path: '/notebooks' });

    expect(await screen.findByText('Open a lab to start its notebook')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Go to my labs' })).toHaveAttribute('href', '/labs');
  });
});

describe('notebook versions', () => {
  beforeEach(() => {
    server.use(...serveLab(serverLab));
  });

  it('lists_versions_in_plain_words_with_open_and_compare', async () => {
    const { user } = renderStudio({ plugins, nav: studentNav, path: `/notebooks/${lab}` });

    const table = await screen.findByRole('list', { name: /Saved versions of your notebook/ });
    expect(within(table).getByText('before trying a bigger learning rate')).toBeInTheDocument();
    expect(within(table).getByText('Saved by you')).toBeInTheDocument();
    expect(within(table).getByText('Automatic: submitted for grading')).toBeInTheDocument();
    expect(within(table).getByText('Automatic: notebook stopped')).toBeInTheDocument();
    expect(within(table).getAllByText('No note')).toHaveLength(2);
    expect(screen.getByText(/We keep your 20 most recent versions/)).toBeInTheDocument();
    expect(screen.getByText(/Start your notebook to save or restore a version\./)).toBeInTheDocument();
    for (const restore of within(table).getAllByRole('button', { name: /^Restore/ })) {
      expect(restore).toBeDisabled();
    }
    const opens = within(table).getAllByRole('link', { name: /^Open/ });
    expect(opens[0]).toHaveAttribute('href', `/notebooks/${lab}/versions/${newest.id}`);

    const picks = within(table).getAllByRole('checkbox', { name: /to compare/ });
    await user.click(nth(picks, 0));
    await user.click(nth(picks, 2));
    expect(screen.getByRole('link', { name: 'Compare the two picked' })).toHaveAttribute(
      'href',
      `/notebooks/${lab}/compare?older=${oldest.id}&newer=${newest.id}`,
    );
    expect(document.body.textContent).not.toMatch(jargon);
  });

  it('says_there_are_no_versions_yet', async () => {
    server.use(serveApi(`/api/notebooks/labs/${lab}/versions`, { ...list, versions: [] }));
    renderStudio({ plugins, nav: studentNav, path: `/notebooks/${lab}` });

    expect(await screen.findByText('No versions yet')).toBeInTheDocument();
  });

  it('saves_a_version_with_a_note', async () => {
    let sent: unknown = undefined;
    server.use(
      http.post(`*/api/notebooks/labs/${lab}/versions`, async ({ request }) => {
        sent = await request.json();
        return HttpResponse.json(newest, { status: 201 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: studentNav, path: `/notebooks/${lab}` });

    await user.click(await screen.findByRole('button', { name: 'Start' }));
    await user.click(await screen.findByRole('button', { name: 'Save version' }));
    const dialog = await screen.findByRole('dialog', { name: 'Save version' });
    await user.type(within(dialog).getByLabelText(/Note \(optional\)/), '  before trying a bigger learning rate ');
    await user.click(within(dialog).getByRole('button', { name: 'Save version' }));

    expect(await screen.findByText('Saved a version of your notebook.')).toBeInTheDocument();
    expect(sent).toEqual({ note: 'before trying a bigger learning rate', notebook: null, automatic: false });
    expect(screen.queryByRole('dialog', { name: 'Save version' })).not.toBeInTheDocument();
  });

  it('shows_the_plain_reason_a_version_was_refused', async () => {
    server.use(
      http.post(`*/api/notebooks/labs/${lab}/versions`, () =>
        HttpResponse.json(
          {
            code: 'notebook_too_large',
            message:
              'This notebook is bigger than 20 MB, so it cannot be saved as a version. Clear the large outputs (Edit, then Clear Outputs of All Cells), save, and try again.',
          },
          { status: 413 },
        ),
      ),
    );
    const { user } = renderStudio({ plugins, nav: studentNav, path: `/notebooks/${lab}` });

    await user.click(await screen.findByRole('button', { name: 'Start' }));
    await user.click(await screen.findByRole('button', { name: 'Save version' }));
    const dialog = await screen.findByRole('dialog', { name: 'Save version' });
    await user.click(within(dialog).getByRole('button', { name: 'Save version' }));

    expect(await within(dialog).findByText(/bigger than 20 MB/)).toBeInTheDocument();
  });

  it('restores_a_version_after_keeping_the_current_notebook', async () => {
    let restored = '';
    const answer: RestoredNotebookVersion = {
      version: submitted,
      saved_current: version('4', 'before_restore', '', '2026-11-21T09:30:00Z'),
      file_name: 'finetune.ipynb',
      notebook: null,
    };
    server.use(
      http.post(`*/api/notebooks/labs/${lab}/versions/:version/restore`, ({ params }) => {
        restored = String(params.version);
        return HttpResponse.json(answer);
      }),
    );
    const { user } = renderStudio({ plugins, nav: studentNav, path: `/notebooks/${lab}` });

    await user.click(await screen.findByRole('button', { name: 'Start' }));
    const table = await screen.findByRole('list', { name: /Saved versions of your notebook/ });
    const restore = nth(within(table).getAllByRole('button', { name: /^Restore/ }), 1);
    await screen.findByRole('button', { name: 'Save version' });
    expect(restore).toBeEnabled();
    await user.click(restore);

    const dialog = await screen.findByRole('dialog', { name: 'Restore this version?' });
    expect(dialog).toHaveTextContent('We save your current notebook as a version first');
    await user.click(within(dialog).getByRole('button', { name: 'Restore this version' }));

    expect(
      await screen.findByText(/Restored the version from .*Your notebook before the restore is saved as a version\./),
    ).toBeInTheDocument();
    expect(restored).toBe(submitted.id);
    expect(screen.queryByRole('dialog', { name: 'Restore this version?' })).not.toBeInTheDocument();
  });

  it('keeps_the_dialog_open_with_the_reason_when_a_restore_fails', async () => {
    server.use(
      http.post(`*/api/notebooks/labs/${lab}/versions/:version/restore`, () =>
        HttpResponse.json(
          { code: 'notebook_not_running', message: 'Start your notebook first, then try again.' },
          { status: 409 },
        ),
      ),
    );
    const { user } = renderStudio({ plugins, nav: studentNav, path: `/notebooks/${lab}` });

    await user.click(await screen.findByRole('button', { name: 'Start' }));
    await screen.findByRole('button', { name: 'Save version' });
    const table = screen.getByRole('list', { name: /Saved versions of your notebook/ });
    await user.click(nth(within(table).getAllByRole('button', { name: /^Restore/ }), 0));
    const dialog = await screen.findByRole('dialog', { name: 'Restore this version?' });
    await user.click(within(dialog).getByRole('button', { name: 'Restore this version' }));

    expect(await within(dialog).findByRole('alert')).toHaveTextContent('Start your notebook first, then try again.');
  });

  it('waits_for_a_browser_notebook_to_open_before_offering_versions', async () => {
    server.use(...serveLab(browserLab));
    const { user } = renderStudio({ plugins, nav: studentNav, path: `/notebooks/${lab}` });

    await user.click(await screen.findByRole('button', { name: 'Start' }));
    expect(await screen.findByTitle('Notebook for Arrays with NumPy')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'More notebook actions' }));
    expect(screen.getByRole('menuitem', { name: 'Save version' })).toHaveAttribute('aria-disabled', 'true');
    await user.click(screen.getByRole('menuitem', { name: 'Earlier versions' }));
    const table = await screen.findByRole('list', { name: /Saved versions of your notebook/ });
    expect(within(table).getAllByRole('button', { name: /^Restore/ })[0]).toBeDisabled();
  });
});

const page: NotebookVersionPage = {
  lab_title: 'Fine-tuning a small transformer',
  student_name: null,
  version: newest,
  cells: [
    { kind: 'markdown', source: '# Arrays', execution_count: null, outputs: [] },
    {
      kind: 'code',
      source: 'print(2 + 2)',
      execution_count: 3,
      outputs: [{ kind: 'text', text: '4\n', media_type: null, data: null }],
    },
    {
      kind: 'code',
      source: '1 / 0',
      execution_count: 4,
      outputs: [{ kind: 'error', text: 'ZeroDivisionError: division by zero', media_type: null, data: null }],
    },
  ],
};

describe('a version, read only', () => {
  it('shows_the_cells_and_outputs_without_a_way_to_change_them', async () => {
    server.use(serveApi(`/api/notebooks/labs/${lab}/versions/${newest.id}`, page));
    renderStudio({ plugins, nav: studentNav, path: `/notebooks/${lab}/versions/${newest.id}` });

    expect(
      await screen.findByRole('heading', { name: /Fine-tuning a small transformer: version from/ }),
    ).toBeInTheDocument();
    expect(screen.getByText(/Read only: nothing you do here changes the notebook\./)).toBeInTheDocument();
    expect(screen.getByText('print(2 + 2)')).toBeInTheDocument();
    expect(screen.getByLabelText('Output of cell 2')).toHaveTextContent('4');
    expect(screen.getByText('ZeroDivisionError: division by zero')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Back to my notebook' })).toHaveAttribute('href', `/notebooks/${lab}`);
    expect(screen.queryByRole('button', { name: /Restore/ })).not.toBeInTheDocument();
    expect(screen.queryByRole('textbox')).not.toBeInTheDocument();
  });
});

const comparison: NotebookVersionComparison = {
  lab_title: 'Fine-tuning a small transformer',
  older: oldest,
  newer: newest,
  cells: [
    {
      change: 'same',
      kind: 'markdown',
      before: 1,
      after: 1,
      source: [{ change: 'same', text: '# Arrays' }],
      outputs: [],
    },
    {
      change: 'changed',
      kind: 'code',
      before: 2,
      after: 2,
      source: [
        { change: 'removed', text: 'learning_rate = 0.001' },
        { change: 'added', text: 'learning_rate = 0.01' },
      ],
      outputs: [
        { change: 'removed', text: 'loss 0.52' },
        { change: 'added', text: 'loss 0.31' },
      ],
    },
    {
      change: 'added',
      kind: 'code',
      before: null,
      after: 3,
      source: [{ change: 'added', text: 'plot(losses)' }],
      outputs: [],
    },
  ],
};

describe('comparing two versions', () => {
  it('shows_what_changed_cell_by_cell_and_hides_unchanged_cells_until_asked', async () => {
    server.use(
      http.get(`*/api/notebooks/labs/${lab}/versions/compare`, ({ request }) => {
        const asked = new URL(request.url).searchParams;
        return asked.get('older') === oldest.id && asked.get('newer') === newest.id
          ? HttpResponse.json(comparison)
          : HttpResponse.json({ code: 'version_not_found', message: 'That version is gone.' }, { status: 404 });
      }),
    );
    const { user } = renderStudio({
      plugins,
      nav: studentNav,
      path: `/notebooks/${lab}/compare?older=${oldest.id}&newer=${newest.id}`,
    });

    expect(
      await screen.findByRole('heading', { name: 'Compare versions of Fine-tuning a small transformer' }),
    ).toBeInTheDocument();
    expect(screen.getByText('1 changed, 1 added, 0 removed, 1 unchanged')).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'Cell 2: Changed' })).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'Cell 3: Added' })).toBeInTheDocument();
    expect(screen.queryByRole('heading', { name: 'Cell 1: Unchanged' })).not.toBeInTheDocument();
    expect(screen.getByText('learning_rate = 0.001', { exact: false }).textContent).toContain('Removed:');
    expect(screen.getByText('loss 0.31', { exact: false }).textContent).toContain('Added:');

    await user.click(screen.getByRole('checkbox', { name: 'Show unchanged cells' }));
    expect(screen.getByRole('heading', { name: 'Cell 1: Unchanged' })).toBeInTheDocument();
    expect(document.body.textContent).not.toMatch(jargon);
  });

  it('asks_for_two_versions_when_none_are_picked', async () => {
    renderStudio({ plugins, nav: studentNav, path: `/notebooks/${lab}/compare` });

    expect(await screen.findByText('Pick two versions to compare')).toBeInTheDocument();
  });
});

describe('a teacher looking at a student', () => {
  const studentList: NotebookVersionList = { ...list, student_name: 'Aarav Sharma' };

  it('lists_the_student_versions_to_read_but_not_restore', async () => {
    server.use(serveApi(`/api/notebooks/labs/${lab}/students/${student}/versions`, studentList));
    renderStudio({ plugins, nav: teacherNav, path: `/notebooks/${lab}/students/${student}` });

    expect(
      await screen.findByRole('heading', { name: 'Aarav Sharma: Fine-tuning a small transformer' }),
    ).toBeInTheDocument();
    expect(screen.getByText(/only the student can restore one/)).toBeInTheDocument();
    const table = screen.getByRole('table', { name: /Saved versions of the student's notebook/ });
    expect(within(table).getAllByRole('link', { name: /^Open/ })[0]).toHaveAttribute(
      'href',
      `/notebooks/${lab}/students/${student}/versions/${newest.id}`,
    );
    expect(screen.queryByRole('button', { name: /Restore/ })).not.toBeInTheDocument();
    expect(screen.queryByRole('checkbox')).not.toBeInTheDocument();
  });

  it('opens_a_student_version_read_only', async () => {
    server.use(
      serveApi(`/api/notebooks/labs/${lab}/students/${student}/versions/${newest.id}`, {
        ...page,
        student_name: 'Aarav Sharma',
      }),
    );
    renderStudio({ plugins, nav: teacherNav, path: `/notebooks/${lab}/students/${student}/versions/${newest.id}` });

    expect(await screen.findByText(/Aarav Sharma, before trying a bigger learning rate/)).toBeInTheDocument();
    expect(screen.getByText('print(2 + 2)')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: "Back to the student's versions" })).toHaveAttribute(
      'href',
      `/notebooks/${lab}/students/${student}`,
    );
    expect(screen.queryByRole('button', { name: /Restore/ })).not.toBeInTheDocument();
  });

  it('says_plainly_when_the_student_is_not_in_a_batch_they_teach', async () => {
    server.use(
      http.get(`*/api/notebooks/labs/${lab}/students/${student}/versions`, () =>
        HttpResponse.json(
          { code: 'not_your_student', message: 'This student is not in a batch you teach for this lab.' },
          { status: 404 },
        ),
      ),
    );
    renderStudio({ plugins, nav: teacherNav, path: `/notebooks/${lab}/students/${student}` });

    expect(await screen.findByText('This student is not in a batch you teach for this lab.')).toBeInTheDocument();
  });

  it('points_teachers_to_grading_from_student_notebooks', async () => {
    renderStudio({ plugins, nav: teacherNav, path: '/notebooks/students' });

    expect(await screen.findByRole('heading', { name: 'Student notebooks' })).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Go to grading' })).toHaveAttribute('href', '/grading/review');
  });
});
