import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it } from 'vitest';
import type { ShellNav } from '../../api/client';
import { failApi, holdApi, serveApi } from '../../mocks/handlers';
import { r0StudentNav } from '../../mocks/navigation';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import type { Board, Job, NewJob, WaitingList } from './api';
import { folderFor } from './NewJobForm';
import { tonight } from './WholeGpuRequestPage';

const jobId = '0193a1c4-5b6e-7c00-8d00-000000000331';
const refusal =
  'This needs more than one GPU share. Ask for a night or weekend whole-GPU time, or reduce the batch size.';

const researcherNav: ShellNav = {
  person: { display_name: 'Dr Meera Rao', roles: ['Researcher'] },
  sections: [
    { title: null, entries: [{ plugin: 'home', path: '/', label: 'Home' }] },
    { title: 'Compute', entries: [{ plugin: 'queue', path: '/experiments', label: 'My experiments' }] },
  ],
};

const adminNav: ShellNav = {
  person: { display_name: 'Lab Admin', roles: ['Admin'] },
  sections: [
    { title: null, entries: [{ plugin: 'home', path: '/', label: 'Home' }] },
    {
      title: 'Administration',
      entries: [
        { plugin: 'queue', path: '/admin/training-queue', label: 'Waiting training jobs' },
      ],
    },
  ],
};

const waiting: Job = {
  id: jobId,
  name: 'resnet-baseline',
  image: 'registry.example.org/reva/pytorch:2.5',
  command: ['python', 'train.py'],
  gpu_shares: 1,
  max_run_hours: 8,
  checkpoint_dir: '/checkpoints/u1/resnet-baseline/',
  datasets: [],
  attempt: 1,
  state: 'waiting',
  outcome: null,
  queued_at: '2026-12-01T15:30:00Z',
  started_at: null,
  finished_at: null,
  position: 2,
  waiting_reason:
    '1 experiment is ahead of it. All GPU shares are busy with other experiments, fine-tune sessions or research models.',
};

const board: Board = {
  jobs: [waiting],
  windows: [],
  images: ['registry.example.org/reva/pytorch:2.5'],
  pool_shares: 4,
  max_run_hours: 72,
  checkpoint_base: '/checkpoints/u1/',
  free_shares: 0,
  cluster_reachable: true,
};

describe('my experiments', () => {
  it('shows_the_queue_position_and_why_the_job_waits', async () => {
    server.use(serveApi('/api/queue/board', board));
    renderStudio({ plugins, nav: researcherNav, path: '/experiments' });

    const table = await screen.findByRole('table', { name: 'Your training jobs' });
    const row = within(table).getAllByRole('row')[1];
    expect(row).toHaveTextContent('resnet-baseline');
    expect(row).toHaveTextContent('Waiting');
    expect(row).toHaveTextContent('Number 2 in the queue');
    expect(row).toHaveTextContent('1 experiment is ahead of it.');
    expect(within(table).getByRole('button', { name: 'Stop resnet-baseline' })).toBeInTheDocument();
  });

  it('resumes_a_stopped_job_from_its_checkpoint', async () => {
    let resumed = false;
    const stopped: Job = { ...waiting, state: 'stopped', position: null, waiting_reason: null, outcome: 'Stopped by you.' };
    server.use(
      serveApi('/api/queue/board', { ...board, jobs: [stopped] }),
      http.post(`*/api/queue/jobs/${jobId}/resume`, () => {
        resumed = true;
        return new HttpResponse(null, { status: 204 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: researcherNav, path: '/experiments' });

    await user.click(await screen.findByRole('button', { name: 'Resume resnet-baseline from its last checkpoint' }));

    expect(await screen.findByText(/is back in the queue and continues from its last checkpoint/)).toBeInTheDocument();
    expect(resumed).toBe(true);
  });

  it('offers_the_first_job_when_there_are_none', async () => {
    server.use(serveApi('/api/queue/board', { ...board, jobs: [] }));
    renderStudio({ plugins, nav: researcherNav, path: '/experiments' });

    expect(await screen.findByRole('heading', { name: 'No training jobs yet' })).toBeInTheDocument();
    expect(screen.getAllByRole('link', { name: 'Queue a training job' }).at(-1)).toHaveAttribute(
      'href',
      '/experiments/new',
    );
  });

  it('shows_loading_while_the_board_is_fetched', async () => {
    server.use(holdApi('/api/queue/board'));
    renderStudio({ plugins, nav: researcherNav, path: '/experiments' });
    expect(await screen.findByText('Loading your training jobs')).toBeInTheDocument();
  });

  it('says_what_failed_when_the_board_cannot_load', async () => {
    server.use(failApi('/api/queue/board', 503, 'Your experiments could not be read from the database.'));
    renderStudio({ plugins, nav: researcherNav, path: '/experiments' });

    expect(await screen.findByRole('alert')).toHaveTextContent('Your experiments could not be read');
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument();
  });

  it('denies_a_person_without_the_queue', async () => {
    renderStudio({ plugins, nav: r0StudentNav, path: '/experiments' });

    expect(await screen.findByRole('heading', { name: 'You do not have access to this page' })).toBeInTheDocument();
  });
});

describe('queue a training job', () => {
  it('sends_the_job_with_defaults_and_a_checkpoint_folder_from_its_name', async () => {
    let sent: NewJob | undefined;
    server.use(
      serveApi('/api/queue/board', board),
      http.post('*/api/queue/jobs', async ({ request }) => {
        sent = (await request.json()) as NewJob;
        return HttpResponse.json({ id: jobId }, { status: 201 });
      }),
    );
    const { user, router } = renderStudio({ plugins, nav: researcherNav, path: '/experiments/new' });

    const form = await screen.findByRole('form', { name: 'Queue a training job' });
    await user.type(within(form).getByRole('textbox', { name: 'Job name' }), 'ResNet Baseline');
    await user.type(within(form).getByRole('textbox', { name: 'Command' }), 'python train.py --epochs 10');
    await user.click(within(form).getByRole('button', { name: 'Queue the job' }));

    await screen.findByRole('heading', { name: 'Training jobs' });
    expect(router.state.location.pathname).toBe('/experiments');
    expect(sent).toEqual({
      name: 'ResNet Baseline',
      image: 'registry.example.org/reva/pytorch:2.5',
      command: ['python', 'train.py', '--epochs', '10'],
      gpu_shares: 1,
      max_run_hours: 8,
      checkpoint_folder: 'resnet-baseline',
      datasets: [],
    });
  });

  it('sends_the_datasets_named_for_the_job', async () => {
    let sent: NewJob | undefined;
    server.use(
      serveApi('/api/queue/board', board),
      http.post('*/api/queue/jobs', async ({ request }) => {
        sent = (await request.json()) as NewJob;
        return HttpResponse.json({ id: jobId }, { status: 201 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: researcherNav, path: '/experiments/new' });

    const form = await screen.findByRole('form', { name: 'Queue a training job' });
    await user.type(within(form).getByRole('textbox', { name: 'Job name' }), 'reviews');
    await user.type(within(form).getByRole('textbox', { name: 'Command' }), 'python train.py');
    await user.type(within(form).getByRole('textbox', { name: 'Datasets (optional)' }), 'kannada-reviews, quiz-answers');
    await user.click(within(form).getByRole('button', { name: 'Queue the job' }));

    await screen.findByRole('heading', { name: 'Training jobs' });
    expect(sent?.datasets).toEqual(['kannada-reviews', 'quiz-answers']);
  });

  it('keeps_quoted_words_together_and_stops_at_an_open_quote', async () => {
    let sent: NewJob | undefined;
    server.use(
      serveApi('/api/queue/board', board),
      http.post('*/api/queue/jobs', async ({ request }) => {
        sent = (await request.json()) as NewJob;
        return HttpResponse.json({ id: jobId }, { status: 201 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: researcherNav, path: '/experiments/new' });

    const form = await screen.findByRole('form', { name: 'Queue a training job' });
    await user.type(within(form).getByRole('textbox', { name: 'Job name' }), 'quoted');
    const command = within(form).getByRole('textbox', { name: 'Command' });
    await user.type(command, 'bash -c "python train.py');
    await user.click(within(form).getByRole('button', { name: 'Queue the job' }));
    expect(screen.getByText('A quote is not closed. Add the missing ".')).toBeInTheDocument();
    expect(sent).toBeUndefined();

    await user.type(command, '"');
    await user.click(within(form).getByRole('button', { name: 'Queue the job' }));
    await screen.findByRole('heading', { name: 'Training jobs' });
    expect(sent?.command).toEqual(['bash', '-c', 'python train.py']);
  });

  it('picks_datasets_from_a_list_and_warns_when_gpu_time_is_short', async () => {
    let sent: NewJob | undefined;
    server.use(
      serveApi('/api/queue/board', board),
      serveApi('/api/datasets/datasets', {
        datasets: [{ slug: 'kannada-reviews', name: 'Kannada reviews', hidden: false, version: 1 }],
      }),
      serveApi('/api/booking/researcher/board', { available_minutes: 120 }),
      http.post('*/api/queue/jobs', async ({ request }) => {
        sent = (await request.json()) as NewJob;
        return HttpResponse.json({ id: jobId }, { status: 201 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: researcherNav, path: '/experiments/new' });

    const form = await screen.findByRole('form', { name: 'Queue a training job' });
    await user.selectOptions(await within(form).findByRole('combobox', { name: 'Datasets (optional)' }), 'kannada-reviews');
    expect(within(form).getByRole('button', { name: 'Remove kannada-reviews' })).toBeInTheDocument();
    expect(await within(form).findByText(/You do not have enough GPU time for this/)).toBeInTheDocument();
    await user.clear(within(form).getByRole('spinbutton', { name: 'Time limit in hours' }));
    await user.type(within(form).getByRole('spinbutton', { name: 'Time limit in hours' }), '2');
    expect(within(form).queryByText(/You do not have enough GPU time/)).toBeNull();

    await user.type(within(form).getByRole('textbox', { name: 'Job name' }), 'reviews');
    await user.type(within(form).getByRole('textbox', { name: 'Command' }), 'python train.py');
    await user.click(within(form).getByRole('button', { name: 'Queue the job' }));
    await screen.findByRole('heading', { name: 'Training jobs' });
    expect(sent?.datasets).toEqual(['kannada-reviews']);
  });

  it('opens_a_failed_job_and_queues_it_again_with_a_change', async () => {
    const failed: Job = {
      ...waiting,
      state: 'failed',
      position: null,
      waiting_reason: null,
      outcome: 'The program ended with exit code 1.',
      command: ['bash', '-c', 'python train.py --lr 1'],
      max_run_hours: 4,
    };
    server.use(serveApi('/api/queue/board', { ...board, jobs: [failed] }));
    const { user } = renderStudio({ plugins, nav: researcherNav, path: '/experiments' });

    await user.click(await screen.findByRole('button', { name: 'Details of resnet-baseline' }));
    const dialog = await screen.findByRole('dialog', { name: 'resnet-baseline' });
    expect(dialog).toHaveTextContent("bash -c 'python train.py --lr 1'");
    expect(dialog).toHaveTextContent('The program ended with exit code 1.');
    await user.click(within(dialog).getByRole('link', { name: 'Change and queue again' }));

    const form = await screen.findByRole('form', { name: 'Queue a training job' });
    expect(within(form).getByRole('textbox', { name: 'Command' })).toHaveValue("bash -c 'python train.py --lr 1'");
    expect(within(form).getByRole('spinbutton', { name: 'Time limit in hours' })).toHaveValue(4);
    await user.click(within(form).getByText('More options'));
    expect(within(form).getByRole('textbox', { name: 'Checkpoint folder' })).toHaveValue('resnet-baseline');
  });

  it('names_the_alternatives_when_a_larger_job_is_refused', async () => {
    const openWindow = {
      id: 'w1',
      starts_at: new Date(Date.now() - 3_600_000).toISOString(),
      ends_at: new Date(Date.now() + 3_600_000).toISOString(),
      gpu_shares: 2,
      reason: 'llama',
      state: 'approved' as const,
      decided_at: null,
    };
    server.use(serveApi('/api/queue/board', { ...board, windows: [openWindow] }), failApi('/api/queue/jobs', 409, refusal, 'post'));
    const { user } = renderStudio({ plugins, nav: researcherNav, path: '/experiments/new' });

    const form = await screen.findByRole('form', { name: 'Queue a training job' });
    await user.type(within(form).getByRole('textbox', { name: 'Job name' }), 'llama-7b');
    await user.type(within(form).getByRole('textbox', { name: 'Command' }), 'python train.py');
    await user.selectOptions(within(form).getByRole('combobox', { name: 'GPU shares' }), '2');
    await user.click(within(form).getByRole('button', { name: 'Queue the job' }));

    const alert = await screen.findByRole('alert');
    expect(alert).toHaveTextContent(refusal);
    expect(within(alert).getByRole('link', { name: 'Ask for whole-GPU time' })).toHaveAttribute(
      'href',
      '/experiments/whole-gpu',
    );
  });

  it('offers_one_share_only_without_approved_whole_gpu_time', async () => {
    server.use(serveApi('/api/queue/board', board));
    renderStudio({ plugins, nav: researcherNav, path: '/experiments/new' });

    const form = await screen.findByRole('form', { name: 'Queue a training job' });
    const options = within(within(form).getByRole('combobox', { name: 'GPU shares' })).getAllByRole('option');
    expect(options.map((option) => option.textContent)).toEqual(['1 × 48 GB']);
    expect(form).toHaveTextContent('Saved under /checkpoints/u1/.');
    expect(form).not.toHaveTextContent('//');
  });

  it('deletes_a_stopped_job', async () => {
    let deleted = false;
    const stopped: Job = { ...waiting, state: 'stopped', position: null, waiting_reason: null, outcome: 'Stopped by you.' };
    server.use(
      serveApi('/api/queue/board', { ...board, jobs: [stopped] }),
      http.delete(`*/api/queue/jobs/${jobId}`, () => {
        deleted = true;
        return new HttpResponse(null, { status: 204 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: researcherNav, path: '/experiments' });

    await user.click(await screen.findByRole('button', { name: 'Delete resnet-baseline from the list' }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Cancel' }));
    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(deleted).toBe(false);

    await user.click(await screen.findByRole('button', { name: 'Delete resnet-baseline from the list' }));
    await user.click(within(await screen.findByRole('dialog', { name: 'Delete resnet-baseline from the list?' })).getByRole('button', { name: 'Delete the job' }));

    expect(await screen.findByText(/was removed from your list/)).toBeInTheDocument();
    expect(deleted).toBe(true);
  });

  it('derives_a_safe_checkpoint_folder', () => {
    expect(folderFor('  My ResNet: run #2 ')).toBe('my-resnet-run-2-');
    expect(folderFor('--x')).toBe('x');
  });
});

describe('whole-GPU windows', () => {
  it('suggests_tonight_from_eight_pm_to_eight_am', () => {
    const { start, end } = tonight(new Date('2026-12-01T10:15:00+05:30'));

    expect(start).toBe('2026-12-01T20:00');
    expect(end).toBe('2026-12-02T08:00');
  });

  it('tells_the_administrator_why_each_job_waits', async () => {
    const waitingList: WaitingList = {
      free_shares: 0,
      booked_shares: 1,
      jobs: [
        {
          id: jobId,
          name: 'resnet-baseline',
          researcher: 'Dr Meera Rao',
          gpu_shares: 1,
          queued_at: '2026-12-01T15:30:00Z',
          position: 1,
          reason:
            'All GPU shares are busy with other experiments, fine-tune sessions or research models. 1 GPU share is held for a booked GPU session that is due now.',
        },
      ],
    };
    server.use(serveApi('/api/queue/waiting', waitingList));
    renderStudio({ plugins, nav: adminNav, path: '/admin/training-queue' });

    const list = await screen.findByRole('list', { name: 'Training jobs waiting for GPU shares' });
    const row = within(list).getAllByRole('listitem')[0];
    expect(row).toHaveTextContent('1. resnet-baseline');
    expect(row).toHaveTextContent('Dr Meera Rao');
    expect(row).toHaveTextContent('waiting since 1 Dec 2026, 21:00');
    expect(row).toHaveTextContent('1 GPU share is held for a booked GPU session that is due now.');
    expect(screen.getByText(/0 GPU shares free for training jobs. 1 GPU share is held/)).toBeInTheDocument();
  });

  it('says_when_no_training_jobs_are_waiting', async () => {
    server.use(serveApi('/api/queue/waiting', { free_shares: 2, booked_shares: 0, jobs: [] }));
    renderStudio({ plugins, nav: adminNav, path: '/admin/training-queue' });

    expect(await screen.findByRole('heading', { name: 'No training jobs are waiting' })).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Review whole-GPU time requests' })).toHaveAttribute('href', '/admin/requests');
  });
});
