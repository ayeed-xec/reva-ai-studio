import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it } from 'vitest';
import type { ShellNav } from '../../api/client';
import { failApi, serveApi } from '../../mocks/handlers';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import type { ClassOptions, ClassRun, RunDetail, RunOptions } from './api';

const runId = '0193a1c4-5b6e-7c00-8d00-000000000301';
const datasetId = '0193a1c4-5b6e-7c00-8d00-0000000000d1';
const batchId = '0193a1c4-5b6e-7c00-8d00-0000000000e1';

const nav: ShellNav = {
  person: { display_name: 'Aarav Sharma', roles: ['Student'] },
  sections: [
    { title: null, entries: [{ plugin: 'home', path: '/', label: 'Home' }] },
    { title: 'Compute', entries: [{ plugin: 'finetune', path: '/finetune', label: 'Fine-tune' }] },
  ],
};

const classOptions: ClassOptions = {
  models: [{ id: 'Qwen/Qwen2.5-0.5B', label: 'Qwen2.5 0.5B', parameters_millions: 494, needs_mib: 3226 }],
  datasets: [{ id: datasetId, name: 'quiz-answers', examples: 120, bytes: 20480, created_at: '2026-12-01T08:00:00Z' }],
  library: [],
  defaults: { lora_rank: 16, micro_batch: 2, seq_len: 512, epochs: 1 },
  lora_ranks: [8, 16],
  seq_lens: [256, 512, 1024],
  max_micro_batch: 4,
  max_epochs: 3,
  budget_mib: 22528,
  slice_memory_gib: 24,
  runs_per_share: 4,
  gpu_shares: 4,
  run_minutes: 30,
  daily_minutes: 90,
  minutes_left: 60,
  dataset_max_kib: 256,
  lab_windows: [],
  queue: { waiting: 3, training: 9 },
};

function studentOptions(changes: Partial<ClassOptions> = {}, teacher = false): RunOptions {
  return {
    scope: 'student',
    templates: [],
    models: [],
    bookings: [],
    continuable: [],
    class: { ...classOptions, ...changes },
    can_open_lab_windows: teacher,
    aidaptiv: null,
  };
}

const waiting: RunDetail = {
  id: runId,
  booking_id: null,
  engine: 'standard',
  offload_claim: null,
  continued_from: null,
  continued_from_name: null,
  name: 'quiz-qlora-1',
  template: 'qlora',
  base_model: 'Qwen/Qwen2.5-0.5B',
  dataset: 'quiz-answers',
  lora_rank: 16,
  epochs: 1,
  namespace: 'reva-finetune',
  job_spec: null,
  state: 'waiting',
  outcome: null,
  started_at: '2026-12-01T09:00:00Z',
  finished_at: null,
  reserved_mib: 3226,
  micro_batch: 2,
  seq_len: 512,
  admitted_at: null,
  time_limit_minutes: null,
  report: null,
  metrics: [],
  artefacts: [],
  cluster_reachable: true,
  queue: { ahead: 2, expected_start: '2026-12-01T09:30:00Z' },
};

function onFinetunePage(choices: RunOptions) {
  server.use(
    serveApi('/api/finetune/run-options', choices),
    serveApi('/api/finetune/runs', { runs: [], cluster_reachable: true }),
  );
  return renderStudio({ plugins, nav, path: '/finetune' });
}

describe('class fine-tuning for students', () => {
  it('shows_minutes_left_and_the_class_queue', async () => {
    onFinetunePage(studentOptions());

    expect(await screen.findByText('60 of 90')).toBeInTheDocument();
    expect(screen.getByText('Waiting in the class queue').parentElement).toHaveTextContent('3');
    expect(screen.getByText(/No booking is needed/)).toBeInTheDocument();
    expect(screen.queryByRole('region', { name: 'Lab windows' })).not.toBeInTheDocument();
  });

  it('tells_a_student_when_their_batch_has_a_lab_window', async () => {
    onFinetunePage(
      studentOptions({
        lab_windows: [
          { id: 'w1', batch_id: batchId, batch: 'CSE 3A', starts_at: '2026-12-01T09:00:00Z', ends_at: '2026-12-01T10:30:00Z' },
        ],
      }),
    );

    expect(await screen.findByText(/Lab window for CSE 3A until .*: runs from your batch go first\./)).toBeInTheDocument();
  });

  it('starts_a_class_run_with_the_usual_settings', async () => {
    let sent: ClassRun | undefined;
    server.use(
      serveApi('/api/finetune/run-options', studentOptions()),
      serveApi(`/api/finetune/runs/${runId}`, waiting),
      http.post('*/api/finetune/class-runs', async ({ request }) => {
        sent = (await request.json()) as ClassRun;
        return HttpResponse.json({ id: runId }, { status: 201 });
      }),
    );
    const { user, router } = renderStudio({ plugins, nav, path: '/finetune/new' });

    const form = await screen.findByRole('form', { name: 'New class fine-tune run' });
    expect(within(form).getByText(/Needs about 3\.2 GB of the 22\.0 GB a class run may use/)).toBeInTheDocument();
    expect(within(form).getByText(/You have 60 minutes left today/)).toBeInTheDocument();
    await user.type(within(form).getByRole('textbox', { name: 'Run name' }), 'quiz-qlora-1');
    await user.click(within(form).getByRole('button', { name: 'Start run' }));

    expect(await screen.findByText(/2 runs are ahead of yours in the class queue\. It should start at about/)).toBeInTheDocument();
    expect(router.state.location.pathname).toBe(`/finetune/runs/${runId}`);
    expect(sent).toEqual({
      name: 'quiz-qlora-1',
      base_model: 'Qwen/Qwen2.5-0.5B',
      dataset_id: datasetId,
      lora_rank: 16,
      micro_batch: 2,
      seq_len: 512,
      epochs: 1,
    });
  });

  it('offers_the_students_own_small_datasets_from_the_library', async () => {
    const libraryId = '0193a1c4-5b6e-7c00-8d00-0000000000d9';
    let sent: ClassRun | undefined;
    server.use(
      serveApi(
        '/api/finetune/run-options',
        studentOptions({
          datasets: [],
          library: [{ id: libraryId, name: 'Kannada reviews', version: 3, bytes: 40960, created_at: '2026-12-02T08:00:00Z' }],
        }),
      ),
      serveApi(`/api/finetune/runs/${runId}`, waiting),
      http.post('*/api/finetune/class-runs', async ({ request }) => {
        sent = (await request.json()) as ClassRun;
        return HttpResponse.json({ id: runId }, { status: 201 });
      }),
    );
    const { user } = renderStudio({ plugins, nav, path: '/finetune/new' });

    const form = await screen.findByRole('form', { name: 'New class fine-tune run' });
    expect(within(form).getByRole('option', { name: 'Kannada reviews, v3 from your datasets' })).toBeInTheDocument();
    await user.type(within(form).getByRole('textbox', { name: 'Run name' }), 'reviews-1');
    await user.click(within(form).getByRole('button', { name: 'Start run' }));

    await screen.findByText(/2 runs are ahead of yours/);
    expect(sent?.dataset_id).toBe(libraryId);
  });

  it('says_in_plain_words_why_a_run_was_refused', async () => {
    const tooBig =
      'Qwen2.5 0.5B is too big for the class GPU with these settings: it needs about 7.4 GB and a class run may use up to 4.0 GB. Choose a smaller model, a shorter sequence length or a smaller micro-batch.';
    server.use(
      serveApi('/api/finetune/run-options', studentOptions()),
      failApi('/api/finetune/class-runs', 403, tooBig, 'post'),
    );
    const { user } = renderStudio({ plugins, nav, path: '/finetune/new' });

    const form = await screen.findByRole('form', { name: 'New class fine-tune run' });
    await user.type(within(form).getByRole('textbox', { name: 'Run name' }), 'too-big');
    await user.selectOptions(within(form).getByRole('combobox', { name: 'Sequence length' }), '1024');
    await user.click(within(form).getByRole('button', { name: 'Start run' }));

    expect(await within(form).findByRole('alert')).toHaveTextContent('too big for the class GPU');
  });

  it('holds_the_start_button_when_no_minutes_are_left', async () => {
    server.use(serveApi('/api/finetune/run-options', studentOptions({ minutes_left: 0 })));
    renderStudio({ plugins, nav, path: '/finetune/new' });

    const form = await screen.findByRole('form', { name: 'New class fine-tune run' });
    expect(within(form).getByText(/used all of today’s fine-tune minutes/)).toBeInTheDocument();
    expect(within(form).getByRole('button', { name: 'Start run' })).toBeDisabled();
  });

  it('says_when_class_fine_tuning_is_not_set_up', async () => {
    server.use(serveApi('/api/finetune/run-options', { ...studentOptions(), class: null }));
    renderStudio({ plugins, nav, path: '/finetune/new' });

    expect(await screen.findByRole('heading', { name: 'Class fine-tuning is not set up yet' })).toBeInTheDocument();
  });

  it('turns_off_new_run_on_the_runs_page_when_the_class_pool_is_not_set_up', async () => {
    onFinetunePage({ ...studentOptions(), class: null });

    expect(await screen.findByRole('heading', { name: 'Class fine-tuning is not set up yet' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'New run' })).toBeDisabled();
    expect(screen.queryByRole('link', { name: 'New run' })).not.toBeInTheDocument();
    expect(screen.queryByText('No fine-tune runs yet')).not.toBeInTheDocument();
  });
});

describe('class fine-tune run page', () => {
  it('lets_a_waiting_run_leave_the_queue', async () => {
    let left = false;
    server.use(
      http.get(`*/api/finetune/runs/${runId}`, () =>
        HttpResponse.json({ ...waiting, state: left ? 'stopped' : 'waiting', queue: left ? null : waiting.queue }),
      ),
      http.post(`*/api/finetune/runs/${runId}/stop`, () => {
        left = true;
        return new HttpResponse(null, { status: 204 });
      }),
    );
    const { user } = renderStudio({ plugins, nav, path: `/finetune/runs/${runId}` });

    expect(await screen.findByText(/2 runs are ahead of yours/)).toBeInTheDocument();
    expect(screen.queryByText(/Job specification/)).not.toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Leave the queue' }));
    expect(left).toBe(false);
    await user.click(within(await screen.findByRole('dialog', { name: 'Leave the queue with quiz-qlora-1?' })).getByRole('button', { name: 'Leave now' }));

    expect(await screen.findByText('quiz-qlora-1 left the class queue.')).toBeInTheDocument();
  });

  it('shows_the_loss_curve_and_a_sample_answer_when_finished', async () => {
    server.use(
      serveApi(`/api/finetune/runs/${runId}`, {
        ...waiting,
        state: 'succeeded',
        queue: null,
        admitted_at: '2026-12-01T09:05:00Z',
        time_limit_minutes: 30,
        finished_at: '2026-12-01T09:30:00Z',
        outcome: 'Trained 120 steps on 80 packed blocks in about 24 minutes; final loss 1.204.',
        report: {
          summary: 'Trained 120 steps on 80 packed blocks in about 24 minutes; final loss 1.204.',
          error: null,
          loss: [
            { step: 10, loss: 2.31 },
            { step: 120, loss: 1.204 },
          ],
          sample: { prompt: 'Question: What is 2+2? Answer:', answer: '4' },
        },
        artefacts: [{ kind: 'adapter', location: `/artefacts/finetune/${runId}/adapter` }],
      }),
    );
    renderStudio({ plugins, nav, path: `/finetune/runs/${runId}` });

    expect(await screen.findByText(/final loss 1\.204/, { selector: 'p' })).toBeInTheDocument();
    expect(screen.getByRole('img', { name: /Training loss by step/ })).toBeInTheDocument();
    expect(screen.getByText('Question: What is 2+2? Answer:')).toBeInTheDocument();
    expect(screen.getByText('4', { selector: 'dd' })).toBeInTheDocument();
    expect(screen.getByText(/may use 3\.2 GB of GPU memory and 30 minutes/)).toBeInTheDocument();
  });

  it('says_what_appears_before_a_run_finishes', async () => {
    server.use(serveApi(`/api/finetune/runs/${runId}`, { ...waiting, state: 'running', queue: null }));
    renderStudio({ plugins, nav, path: `/finetune/runs/${runId}` });

    expect(await screen.findByText(/its loss curve and a sample answer from the trained model appear here/)).toBeInTheDocument();
  });
});

describe('lab windows for teachers', () => {
  it('opens_a_lab_window_for_a_batch_the_teacher_teaches', async () => {
    let opened: unknown;
    server.use(
      serveApi('/api/people/teaching/cohorts', {
        cohorts: [{ id: batchId, name: 'CSE 3A', programme: null, year_of_study: 3, enrolled: 60, faculty: [] }],
      }),
      serveApi('/api/finetune/lab-windows', { windows: [] }),
      http.post('*/api/finetune/lab-windows', async ({ request }) => {
        opened = await request.json();
        return HttpResponse.json({ id: 'w1' }, { status: 201 });
      }),
    );
    const { user } = onFinetunePage(studentOptions({}, true));

    const form = await screen.findByRole('form', { name: 'Open a lab window' });
    expect(screen.getByText(/No lab window is open/)).toBeInTheDocument();
    await user.click(within(form).getByRole('button', { name: 'Open lab window' }));

    expect(await screen.findByText(/Lab window open for 90 minutes/)).toBeInTheDocument();
    expect(opened).toEqual({ batch_id: batchId, minutes: 90 });
  });
});
