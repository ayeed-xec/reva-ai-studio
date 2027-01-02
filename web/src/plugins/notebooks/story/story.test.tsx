import { render, screen, waitFor, within } from '@testing-library/react';
import userEvent from '@testing-library/user-event';
import { http, HttpResponse } from 'msw';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import type { ShellNav } from '../../../api/client';
import { serveApi } from '../../../mocks/handlers';
import { server } from '../../../mocks/server';
import { renderStudio } from '../../../test/renderStudio';
import { plugins } from '../..';
import { addOwn, chapterSteps, emptyProgress, notebookText, savedWork } from './format';
import { StoryKernel, type CellOutput } from './kernel';
import { readStory } from './readStory';
import { Sound } from './Sound';
import { addOutput } from './useStory';

const lab = '0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a01';
const assignment = '0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a21';

const nav: ShellNav = {
  person: { display_name: 'Aarav Sharma', roles: ['Student'] },
  sections: [{ title: 'Learn', entries: [{ plugin: 'notebooks', path: '/notebooks', label: 'Notebooks' }] }],
};

const meta = (kind: string, chapter: string, extra: object = {}) => ({ reva_story: { kind, chapter, ...extra } });

const notebook = {
  nbformat: 4,
  nbformat_minor: 5,
  metadata: {
    reva_story: {
      format: 1,
      title: 'The empty dock',
      tagline: 'Where did the bikes go?',
      skills: ['Averages'],
      minutes: 10,
      packages: ['pandas'],
      brief: 'Every dock is empty.',
      files: [
        {
          name: 'bikes.csv',
          about: 'One row is one hour.',
          rows: 17379,
          unit: 'rows',
          licence: 'CC BY 4.0',
          source: 'UCI',
          source_url: 'https://example.org/bikes',
          columns: [{ name: 'hour', about: '0 is midnight', range: '0 to 23', bars: [1, 2, 3] }],
        },
      ],
      marks: [{ criterion: 'Reads the data', points: 10 }],
      chapters: [
        { id: 'one', title: 'The call', summary: 'Meet the problem.' },
        { id: 'two', title: 'The answer', summary: 'Solve it.' },
      ],
    },
  },
  cells: [
    { cell_type: 'code', id: 'setup', source: 'secret_setup = 1', metadata: meta('setup', 'one'), outputs: [] },
    { cell_type: 'markdown', id: 'text', source: 'The phone rings.', metadata: meta('text', 'one') },
    {
      cell_type: 'markdown',
      id: 'guess',
      source: 'When?',
      metadata: meta('question', 'one', {
        prompt: 'When is the rush?',
        options: [
          { text: 'At eight', reply: 'Close.', right: false },
          { text: 'At five', reply: 'Exactly.', right: true },
        ],
      }),
    },
    {
      cell_type: 'code',
      id: 'task',
      source: 'total = 42',
      metadata: meta('task', 'two', { title: 'Count them', check: 'assert total', success: 'Found them all.', hints: ['Use len.'] }),
      outputs: [],
    },
    {
      cell_type: 'code',
      id: 'blank',
      source: 'mean = ____',
      metadata: meta('task', 'two', { title: 'Average them', check: 'assert mean', success: 'Done.', hints: [] }),
      outputs: [],
    },
  ],
};

interface Sent {
  id: number;
  type: string;
  code?: string;
}

const sent: Sent[] = [];

class FakeWorker {
  onmessage: ((event: { data: unknown }) => void) | null = null;
  onerror: (() => void) | null = null;
  postMessage(message: Sent) {
    sent.push(message);
    queueMicrotask(() => {
      if (message.type === 'run') {
        this.onmessage?.({ data: { type: 'output', id: message.id, output: { kind: 'text', stream: 'stdout', text: '42\n' } } });
      }
      this.onmessage?.({ data: { type: 'done', id: message.id, value: { passed: true, message: '', seconds: 0.5, gpu: false, memory: 64 } } });
    });
  }
  terminate() {
    this.onmessage = null;
  }
}

beforeEach(() => {
  sent.length = 0;
  window.localStorage.clear();
  vi.stubGlobal('Worker', FakeWorker);
  Element.prototype.scrollIntoView = () => undefined;
  const page = {
    title: 'The empty dock',
    runs_in: 'browser',
    server: null,
    browser_ready: true,
    datasets_too_large: false,
    address: '',
    notebook_file: 'notebook.ipynb',
    grading_assignment: assignment,
    runtime: { lab_allows: 'browser', machines: [], minutes_left: 0, minutes_per_day: 0 },
    objective: '',
    steps: [],
  };
  server.use(
    serveApi(`/api/notebooks/labs/${lab}`, page),
    serveApi(`/api/notebooks/lite/${lab}/files/notebook.ipynb`, notebook),
    serveApi(`/api/notebooks/labs/${lab}/versions`, { lab_title: '', student_name: null, keeps: 50, largest_bytes: 1, versions: [] }),
    serveApi(`/api/grading/my/assignments/${assignment}`, { assignment: { due_at: '2099-01-10T04:23:00Z' }, submissions: [], result: null, extension: null }),
    http.post(`*/api/notebooks/labs/${lab}/start`, () => HttpResponse.json(page)),
    http.post(`*/api/notebooks/labs/${lab}/stop`, () => new HttpResponse(null, { status: 204 })),
  );
});

afterEach(() => {
  vi.unstubAllGlobals();
});

describe('story format', () => {
  it('leaves_an_ordinary_notebook_to_the_notebook_page', () => {
    expect(readStory({ cells: [], metadata: {} })).toBeNull();
    expect(readStory('not a notebook')).toBeNull();
  });

  it('puts_the_students_code_back_into_the_notebook_that_is_submitted', () => {
    const story = readStory(notebook);
    if (story === null) {
      throw new Error('the story was not read');
    }
    const progress = { ...emptyProgress, sources: { task: 'total = 7' } };
    const written = JSON.parse(notebookText(story, progress)) as typeof notebook;
    expect(written.cells[3]?.source).toBe('total = 7');
    expect(written.cells[0]?.source).toBe('secret_setup = 1');
    const cells = written.cells.map((cell) => ({ kind: cell.cell_type, source: cell.source }));
    expect(savedWork(story, cells)).toEqual({ sources: { task: 'total = 7' }, own: [] });
    expect(savedWork(story, cells.slice(1))).toBeNull();
    expect(chapterSteps(story, 'two', { ...progress, done: { task: true } })).toEqual({ done: 1, total: 2 });
  });

  it('keeps_the_students_own_cells_in_their_place', () => {
    const story = readStory(notebook);
    if (story === null) {
      throw new Error('the story was not read');
    }
    const first = addOwn([], 'task', 'own-1');
    const own = addOwn(first, 'own-1', 'own-2').map((cell) => ({ ...cell, source: `print("${cell.id}")` }));
    const written = JSON.parse(notebookText(story, { ...emptyProgress, own })) as typeof notebook;
    expect(written.cells.map((cell) => cell.id)).toEqual(['setup', 'text', 'guess', 'task', 'own-1', 'own-2', 'blank']);
    const cells = written.cells.map((cell) => ({ kind: cell.cell_type, source: cell.source }));
    expect(savedWork(story, cells)?.own.map(({ after, source }) => ({ after, source }))).toEqual([
      { after: 'task', source: 'print("own-1")' },
      { after: 'task', source: 'print("own-2")' },
    ]);
  });

  it('joins_printed_text_that_arrives_in_pieces', () => {
    const piece = (text: string): CellOutput => ({ kind: 'text', stream: 'stdout', text });
    expect(addOutput([piece('a')], piece('b'))).toEqual([piece('ab')]);
  });
});

describe('story lab', () => {
  it('runs_earlier_code_first_then_checks_the_students_step', async () => {
    const { user } = renderStudio({ plugins, nav, path: `/notebooks/${lab}` });

    await user.click(await screen.findByRole('button', { name: 'Start the lab' }, { timeout: 5000 }));
    expect(screen.getByText('The phone rings.')).toBeInTheDocument();
    expect(screen.queryByText(/secret_setup/)).not.toBeInTheDocument();
    await user.click(screen.getByRole('radio', { name: 'At five' }));
    expect(screen.getByText('Exactly.')).toBeInTheDocument();

    await user.click(screen.getByRole('button', { name: 'Next: The answer' }));
    const task = screen.getByRole('region', { name: 'Count them' });
    await user.click(within(task).getByRole('button', { name: 'Give me a hint' }));
    expect(within(task).getByText('Use len.')).toBeInTheDocument();
    await user.click(within(task).getByRole('button', { name: 'Run and check' }));
    expect(await within(task).findByText('Found them all.')).toBeInTheDocument();
    expect(within(task).getByText('CPU, 0.5 s')).toBeInTheDocument();
    expect(screen.getByTitle('CPU, 64 MB of memory in use')).toHaveTextContent('64 MB');
    expect(sent.filter(({ type }) => type === 'run').map(({ code }) => code)).toEqual(['secret_setup = 1', 'total = 42']);

    await user.click(screen.getByRole('button', { name: 'Add a cell after Count them' }));
    const own = screen.getByRole('region', { name: 'Your own cell' });
    await user.click(within(own).getByRole('button', { name: 'Run' }));
    expect(await within(own).findByText('[2]')).toBeInTheDocument();
    await user.click(within(own).getByRole('button', { name: 'Delete' }));
    expect(screen.queryByRole('region', { name: 'Your own cell' })).not.toBeInTheDocument();

    const blank = screen.getByRole('region', { name: 'Average them' });
    await user.click(within(blank).getByRole('button', { name: 'Run and check' }));
    expect(within(blank).getByText(/Replace each ____/)).toBeInTheDocument();
    expect(screen.getByText('2 of 3 steps')).toBeInTheDocument();
  });

  it('shows_the_data_beside_the_notebook', async () => {
    const { user } = renderStudio({ plugins, nav, path: `/notebooks/${lab}` });

    expect(await screen.findByText('Every dock is empty.', undefined, { timeout: 5000 })).toBeInTheDocument();
    expect(screen.getByText('Reads the data')).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Start the lab' }));
    await user.click(screen.getByRole('button', { name: 'Data' }));
    const panel = screen.getByRole('complementary', { name: 'Data' });
    expect(within(panel).getByText('17,379 rows, CC BY 4.0')).toBeInTheDocument();
    expect(within(panel).getByRole('img', { name: 'How the values of hour are spread' })).toBeInTheDocument();
    expect(within(panel).getByRole('link', { name: 'UCI' })).toHaveAttribute('href', 'https://example.org/bikes');
    await user.click(within(panel).getByRole('button', { name: 'Close the data panel' }));
    expect(screen.queryByRole('complementary', { name: 'Data' })).not.toBeInTheDocument();
  });

  it('submits_the_notebook_for_grading', async () => {
    let body: unknown = null;
    server.use(
      http.post(`*/api/grading/my/assignments/${assignment}/submissions`, async ({ request }) => {
        body = await request.json();
        return HttpResponse.json({}, { status: 201 });
      }),
    );
    const { user } = renderStudio({ plugins, nav, path: `/notebooks/${lab}` });

    await user.click(await screen.findByRole('button', { name: 'Start the lab' }, { timeout: 5000 }));
    await user.click(screen.getByRole('button', { name: 'Next: The answer' }));
    await user.click(screen.getByRole('button', { name: 'Submit my work' }));
    await waitFor(() => {
      expect(body).toEqual(notebook);
    });
  });
});

async function editTask(user: ReturnType<typeof renderStudio>['user']) {
  await user.click(await screen.findByRole('button', { name: 'Start the lab' }, { timeout: 5000 }));
  await user.click(screen.getByRole('button', { name: 'Next: The answer' }));
  await user.click(screen.getByRole('button', { name: 'Add a cell after Count them' }));
}

const savedVersion = {
  id: '0190a1b2-c3d4-7e5f-8a9b-0c1d2e3f4a31',
  saved_at: '2027-01-01T08:00:00Z',
  kind: 'manual',
  note: 'Chapter 2',
  file_name: 'notebook.ipynb',
  bytes: 10,
};

describe('keeping the work', () => {
  it('says_when_the_work_is_only_in_this_browser_and_saves_it_on_request', async () => {
    let online = false;
    const notes: unknown[] = [];
    server.use(
      http.post(`*/api/notebooks/labs/${lab}/versions`, async ({ request }) => {
        if (!online) {
          return HttpResponse.error();
        }
        notes.push(await request.json());
        return HttpResponse.json(savedVersion, { status: 201 });
      }),
    );
    const { user } = renderStudio({ plugins, nav, path: `/notebooks/${lab}` });
    await editTask(user);
    await user.click(screen.getByRole('button', { name: 'Save' }));

    expect(await screen.findByText(/only in this browser/)).toBeInTheDocument();
    online = true;
    await user.click(screen.getByRole('button', { name: 'Save now' }));

    expect(await screen.findByText('Saved')).toBeInTheDocument();
    expect(notes).toHaveLength(1);
    expect(screen.queryByText(/only in this browser/)).not.toBeInTheDocument();
  });

  it('tells_the_server_which_saves_are_automatic', async () => {
    let online = false;
    const saves: unknown[] = [];
    server.use(
      http.post(`*/api/notebooks/labs/${lab}/versions`, async ({ request }) => {
        saves.push(((await request.json()) as { automatic: boolean }).automatic);
        return online ? HttpResponse.json(savedVersion, { status: 201 }) : HttpResponse.error();
      }),
    );
    const { user } = renderStudio({ plugins, nav, path: `/notebooks/${lab}` });
    await editTask(user);
    await user.click(screen.getByRole('button', { name: 'Save' }));
    expect(await screen.findByText(/only in this browser/)).toBeInTheDocument();

    online = true;
    window.dispatchEvent(new Event('online'));

    expect(await screen.findByText('Saved')).toBeInTheDocument();
    expect(saves).toEqual([false, true]);
  });

  it('does_not_open_an_empty_lab_when_the_saved_work_cannot_be_loaded', async () => {
    server.use(http.get(`*/api/notebooks/labs/${lab}/versions`, () => new HttpResponse(null, { status: 503 })));
    renderStudio({ plugins, nav, path: `/notebooks/${lab}` });

    expect(await screen.findByText('Your saved work could not be loaded', undefined, { timeout: 5000 })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Start the lab' })).not.toBeInTheDocument();
  });

  it('puts_an_earlier_save_back', async () => {
    const earlier = { ...notebook, cells: notebook.cells.map((cell) => (cell.id === 'task' ? { ...cell, source: 'total = 7' } : cell)) };
    server.use(
      serveApi(`/api/notebooks/labs/${lab}/versions`, { lab_title: '', student_name: null, keeps: 20, largest_bytes: 1, versions: [savedVersion] }),
      serveApi(`/api/notebooks/labs/${lab}/versions/${savedVersion.id}`, {
        lab_title: '',
        student_name: null,
        version: savedVersion,
        cells: notebook.cells.map((cell) => ({ kind: cell.cell_type, source: cell.source, execution_count: null, outputs: [] })),
      }),
      http.post(`*/api/notebooks/labs/${lab}/versions/${savedVersion.id}/restore`, () =>
        HttpResponse.json({ version: savedVersion, saved_current: null, file_name: 'notebook.ipynb', notebook: JSON.stringify(earlier) }),
      ),
    );
    const { user } = renderStudio({ plugins, nav, path: `/notebooks/${lab}` });
    await user.click(await screen.findByRole('button', { name: 'Earlier saves' }, { timeout: 5000 }));
    await user.click(screen.getByRole('button', { name: /^Restore/ }));
    await user.click(screen.getByRole('button', { name: 'Restore this version' }));
    await waitFor(() => {
      expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    });
    await user.click(screen.getByRole('button', { name: 'Start the lab' }));
    await user.click(screen.getByRole('button', { name: 'Next: The answer' }));

    const task = screen.getByRole('region', { name: 'Count them' });
    expect(within(task).getByText('7')).toBeInTheDocument();
    await user.click(within(task).getByRole('button', { name: 'Reset' }));
    await user.click(screen.getByRole('button', { name: 'Cancel' }));
    expect(within(task).getByText('7')).toBeInTheDocument();
    await user.click(within(task).getByRole('button', { name: 'Reset' }));
    await user.click(screen.getByRole('button', { name: 'Put it back' }));
    expect(within(task).getByText('42')).toBeInTheDocument();
  });

  it('shows_when_the_lab_is_due_before_it_is_started', async () => {
    renderStudio({ plugins, nav, path: `/notebooks/${lab}` });

    expect(await screen.findByText('Due 10 Jan 2099, 09:53', undefined, { timeout: 5000 })).toBeInTheDocument();
  });
});

describe('python that stops', () => {
  it('ends_every_waiting_cell_when_the_student_stops_one', async () => {
    class SlowWorker extends FakeWorker {
      override postMessage(message: Sent) {
        if (message.type !== 'run') {
          super.postMessage(message);
        }
      }
    }
    vi.stubGlobal('Worker', SlowWorker);
    const kernel = new StoryKernel(lab, [], 'cpu');
    await kernel.ready;
    const running = kernel.run('1', () => undefined, () => undefined);
    kernel.close();

    await expect(running).rejects.toThrow('Python was stopped.');
    await expect(kernel.run('2', () => undefined, () => undefined)).rejects.toThrow('Python was stopped.');
  });

  it('frees_run_all_after_a_stop_while_an_earlier_step_was_running', async () => {
    class StuckWorker extends FakeWorker {
      override postMessage(message: Sent) {
        if (message.type !== 'run') {
          super.postMessage(message);
        }
      }
    }
    vi.stubGlobal('Worker', StuckWorker);
    const { user } = renderStudio({ plugins, nav, path: `/notebooks/${lab}` });
    await user.click(await screen.findByRole('button', { name: /Start the lab|Continue/ }, { timeout: 5000 }));
    expect(screen.getByRole('button', { name: 'Run all' })).toBeDisabled();
    await user.click(screen.getByRole('button', { name: 'Next: The answer' }));
    await user.click(screen.getByRole('button', { name: 'Run all' }));
    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Run all' })).toHaveAttribute('aria-busy', 'true');
    });
    await user.click(within(screen.getByRole('region', { name: 'Count them' })).getByRole('button', { name: 'Stop' }));

    await waitFor(() => {
      expect(screen.getByRole('button', { name: 'Run all' })).not.toHaveAttribute('aria-busy', 'true');
    });
  });

  it('offers_to_start_python_again_when_it_did_not_start', async () => {
    class BrokenWorker extends FakeWorker {
      override postMessage(message: Sent) {
        queueMicrotask(() => {
          this.onmessage?.({ data: { type: 'failed', id: message.id, message: 'no network' } });
        });
      }
    }
    vi.stubGlobal('Worker', BrokenWorker);
    const { user } = renderStudio({ plugins, nav, path: `/notebooks/${lab}` });

    const again = await screen.findByRole('button', { name: 'Start Python again' }, { timeout: 5000 });
    vi.stubGlobal('Worker', FakeWorker);
    await user.click(again);
    await waitFor(() => {
      expect(screen.queryByText(/Python is not running/)).not.toBeInTheDocument();
    });
  });
});

describe('sound and model loading', () => {
  it('plays_a_sound_and_lets_the_student_stop_it', async () => {
    const close = vi.fn(() => Promise.resolve());
    const start = vi.fn();
    class FakeContext {
      currentTime = 0;
      destination = {};
      close = close;
      decodeAudioData = () => Promise.resolve({ duration: 1 });
    }
    class FakeSource {
      onended = null;
      connect = () => undefined;
      start = start;
    }
    vi.stubGlobal('AudioContext', FakeContext);
    vi.stubGlobal('AudioBufferSourceNode', FakeSource);
    const user = userEvent.setup();
    render(<Sound sound={{ kind: 'audio', data: 'UklG', title: 'Left', seconds: 1, wave: [0.2, 1] }} />);

    await user.click(screen.getByRole('button', { name: 'Play Left' }));
    await user.click(await screen.findByRole('button', { name: 'Stop Left' }));

    expect(start).toHaveBeenCalledOnce();
    expect(close).toHaveBeenCalledOnce();
    expect(screen.getByRole('button', { name: 'Play Left' })).toBeInTheDocument();
  });

  it('passes_on_how_far_a_model_has_loaded', async () => {
    class LoadingWorker extends FakeWorker {
      override postMessage(message: Sent) {
        if (message.type === 'run') {
          this.onmessage?.({ data: { type: 'progress', id: message.id, progress: { label: 'Loading Granite, 350 MB', part: 0.5 } } });
        }
        super.postMessage(message);
      }
    }
    vi.stubGlobal('Worker', LoadingWorker);
    const heard = vi.fn();
    const kernel = new StoryKernel(lab, [], 'gpu');

    await kernel.run('1', () => undefined, heard);

    expect(heard).toHaveBeenCalledWith({ label: 'Loading Granite, 350 MB', part: 0.5 });
  });
});
