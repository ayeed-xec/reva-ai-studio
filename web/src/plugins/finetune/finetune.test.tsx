import { screen, waitFor, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it } from 'vitest';
import type { ShellNav } from '../../api/client';
import { failApi, holdApi, serveApi } from '../../mocks/handlers';
import { r0StudentNav } from '../../mocks/navigation';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import type { NewRun, RunDetail, RunOptions, RunSummary } from './api';

const runId = '0193a1c4-5b6e-7c00-8d00-000000000214';
const bookingId = '0193a1c4-5b6e-7c00-8d00-0000000000b3';

const studentNav: ShellNav = {
  person: { display_name: 'Aarav Sharma', roles: ['Student'] },
  sections: [
    { title: null, entries: [{ plugin: 'home', path: '/', label: 'Home' }] },
    { title: 'Compute', entries: [{ plugin: 'finetune', path: '/finetune', label: 'Fine-tune' }] },
  ],
};

const summary: RunSummary = {
  id: runId,
  name: 'headlines-lora-2',
  template: 'lora',
  base_model: 'meta-llama/Llama-3.2-1B',
  state: 'running',
  started_at: '2026-12-01T09:00:00Z',
  finished_at: null,
  engine: 'standard',
  continued_from: null,
  continued_from_name: null,
};

const options: RunOptions = {
  scope: 'research',
  templates: [
    { id: 'lora', label: 'LoRA', summary: 'Trains low-rank adapters on a 16-bit copy of the base model.' },
    { id: 'qlora', label: 'QLoRA', summary: 'Trains low-rank adapters on a 4-bit quantised copy of the base model.' },
  ],
  models: [
    { id: 'meta-llama/Llama-3.2-1B', label: 'Llama 3.2 1B', parameters_millions: 1236, lora_gib: 6, full_gib: 24 },
    { id: 'meta-llama/Llama-3.1-8B', label: 'Llama 3.1 8B', parameters_millions: 8030, lora_gib: 28, full_gib: 157 },
  ],
  bookings: [
    {
      id: bookingId,
      slice: 'S3',
      memory_gib: 24,
      starts_at: '2026-12-01T08:30:00Z',
      ends_at: '2026-12-01T10:30:00Z',
    },
  ],
  continuable: [],
  class: null,
  can_open_lab_windows: false,
  aidaptiv: null,
};

const detail: RunDetail = {
  ...summary,
  booking_id: bookingId,
  offload_claim: null,
  dataset: 'y3/amazon_reviews_polarity',
  lora_rank: 16,
  epochs: 3,
  namespace: 'reva-finetune',
  job_spec: { apiVersion: 'batch/v1', kind: 'Job' },
  outcome: null,
  reserved_mib: null,
  micro_batch: null,
  seq_len: null,
  admitted_at: null,
  time_limit_minutes: null,
  report: null,
  queue: null,
  metrics: [
    { metric: 'gpu_memory_used_bytes', value: 21.5 * 1024 ** 3, recorded_at: '2026-12-01T09:20:00Z' },
    { metric: 'gpu_utilisation_percent', value: 87, recorded_at: '2026-12-01T09:20:00Z' },
  ],
  artefacts: [],
  cluster_reachable: true,
};

const withAidaptiv: RunOptions = {
  ...options,
  templates: [
    ...options.templates,
    { id: 'full', label: 'Full fine-tune', summary: 'Updates every weight of the model.' },
  ],
  aidaptiv: { slice_memory_gib: 24, free_slots: 3, total_slots: 4, templates: ['lora', 'full'] },
};

function withOptions(choices: RunOptions = options) {
  server.use(serveApi('/api/finetune/run-options', choices));
}

describe('fine-tune runs', () => {
  it('lists_each_run_with_its_state_in_words', async () => {
    withOptions();
    server.use(serveApi('/api/finetune/runs', { runs: [summary], cluster_reachable: true }));
    renderStudio({ plugins, nav: studentNav, path: '/finetune' });

    const table = await screen.findByRole('table', { name: 'Fine-tune runs' });
    const rows = within(table).getAllByRole('row').slice(1);
    expect(rows).toHaveLength(1);
    expect(rows[0]).toHaveTextContent('headlines-lora-2');
    expect(rows[0]).toHaveTextContent('LoRA');
    expect(rows[0]).toHaveTextContent('Running');
    expect(within(table).getByRole('link', { name: 'headlines-lora-2' })).toHaveAttribute(
      'href',
      `/finetune/runs/${runId}`,
    );
  });

  it('shows_loading_while_the_runs_are_fetched', async () => {
    withOptions();
    server.use(holdApi('/api/finetune/runs'));
    renderStudio({ plugins, nav: studentNav, path: '/finetune' });

    expect(await screen.findByText('Loading your fine-tune runs')).toBeInTheDocument();
  });

  it('says_when_there_are_no_runs_yet', async () => {
    withOptions();
    server.use(serveApi('/api/finetune/runs', { runs: [], cluster_reachable: true }));
    renderStudio({ plugins, nav: studentNav, path: '/finetune' });

    expect(await screen.findByRole('heading', { name: 'No fine-tune runs yet' })).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'New run' })).toHaveAttribute('href', '/finetune/new');
  });

  it('warns_when_the_cluster_did_not_answer', async () => {
    withOptions();
    server.use(serveApi('/api/finetune/runs', { runs: [summary], cluster_reachable: false }));
    renderStudio({ plugins, nav: studentNav, path: '/finetune' });

    expect(await screen.findByText(/the states shown are the last ones recorded/)).toBeInTheDocument();
  });

  it('offers_retry_when_the_runs_cannot_be_loaded', async () => {
    withOptions();
    server.use(failApi('/api/finetune/runs', 503, 'The fine-tune records could not be read from the database.'));
    renderStudio({ plugins, nav: studentNav, path: '/finetune' });

    expect(await screen.findByRole('alert')).toHaveTextContent('The fine-tune records could not be read');
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument();
  });

  it('denies_a_person_without_fine_tune', async () => {
    renderStudio({ plugins, nav: r0StudentNav, path: '/finetune' });

    expect(await screen.findByRole('heading', { name: 'You do not have access to this page' })).toBeInTheDocument();
  });
});

describe('new fine-tune run', () => {
  it('offers_the_researchers_bookings_and_starts_the_run', async () => {
    let sent: NewRun | undefined;
    server.use(
      serveApi('/api/finetune/run-options', options),
      serveApi(`/api/finetune/runs/${runId}`, detail),
      http.post('*/api/finetune/runs', async ({ request }) => {
        sent = (await request.json()) as NewRun;
        return HttpResponse.json({ id: runId }, { status: 201 });
      }),
    );
    const { user, router } = renderStudio({ plugins, nav: studentNav, path: '/finetune/new' });

    const form = await screen.findByRole('form', { name: 'New fine-tune run' });
    expect(within(form).getByRole('combobox', { name: 'Booking' })).toHaveTextContent('GPU share S3 (24 GB)');
    expect(within(form).getByText(/Your session will close while the run uses the GPU/)).toBeInTheDocument();
    await user.type(within(form).getByRole('textbox', { name: 'Run name' }), 'headlines-lora-2');
    await user.type(within(form).getByRole('textbox', { name: 'Dataset' }), 'y3/amazon_reviews_polarity');
    await user.selectOptions(within(form).getByRole('combobox', { name: 'Template' }), 'qlora');
    await user.click(within(form).getByRole('button', { name: 'Start run' }));

    expect(await screen.findByRole('heading', { name: 'headlines-lora-2' })).toBeInTheDocument();
    expect(router.state.location.pathname).toBe(`/finetune/runs/${runId}`);
    expect(sent).toEqual({
      name: 'headlines-lora-2',
      booking_id: bookingId,
      template: 'qlora',
      base_model: 'meta-llama/Llama-3.2-1B',
      dataset: 'y3/amazon_reviews_polarity',
      lora_rank: 16,
      epochs: 3,
    });
  });

  it('continues_an_earlier_run_with_its_base_model_and_rank', async () => {
    const earlierId = '0193a1c4-5b6e-7c00-8d00-000000000101';
    let sent: NewRun | undefined;
    server.use(
      serveApi('/api/finetune/run-options', {
        ...options,
        continuable: [
          {
            id: earlierId,
            name: 'headlines-first',
            template: 'lora',
            base_model: 'meta-llama/Llama-3.1-8B',
            lora_rank: 8,
            finished_at: '2026-11-30T12:00:00Z',
          },
          {
            id: '0193a1c4-5b6e-7c00-8d00-000000000102',
            name: 'reviews-qlora',
            template: 'qlora',
            base_model: 'meta-llama/Llama-3.2-1B',
            lora_rank: 16,
            finished_at: '2026-11-29T12:00:00Z',
          },
        ],
      }),
      serveApi(`/api/finetune/runs/${runId}`, {
        ...detail,
        continued_from: earlierId,
        continued_from_name: 'headlines-first',
      }),
      http.post('*/api/finetune/runs', async ({ request }) => {
        sent = (await request.json()) as NewRun;
        return HttpResponse.json({ id: runId }, { status: 201 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: studentNav, path: '/finetune/new' });

    const form = await screen.findByRole('form', { name: 'New fine-tune run' });
    const choice = within(form).getByRole('combobox', { name: 'Continue from' });
    expect(within(choice).getAllByRole('option').map((option) => option.textContent)).toEqual([
      'A new adapter',
      'headlines-first',
    ]);
    await user.type(within(form).getByRole('textbox', { name: 'Run name' }), 'headlines-second');
    await user.type(within(form).getByRole('textbox', { name: 'Dataset' }), 'y3/headlines_2026');
    await user.selectOptions(choice, earlierId);
    expect(within(form).getByRole('combobox', { name: 'Base model' })).toBeDisabled();
    expect(within(form).getByRole('combobox', { name: 'Base model' })).toHaveValue('meta-llama/Llama-3.1-8B');
    expect(within(form).getByRole('combobox', { name: 'LoRA rank' })).toHaveValue('8');
    await user.click(within(form).getByRole('button', { name: 'Start run' }));

    expect(await screen.findByRole('link', { name: 'headlines-first' })).toHaveAttribute(
      'href',
      `/finetune/runs/${earlierId}`,
    );
    expect(sent).toEqual({
      name: 'headlines-second',
      booking_id: bookingId,
      template: 'lora',
      base_model: 'meta-llama/Llama-3.1-8B',
      dataset: 'y3/headlines_2026',
      lora_rank: 8,
      epochs: 3,
      continue_from: earlierId,
    });
  });

  it('shows_why_the_server_refused_the_run', async () => {
    server.use(
      serveApi('/api/finetune/run-options', options),
      failApi(
        '/api/finetune/runs',
        409,
        'Your booking on S3 ended at 10:30 UTC on 2026-12-01. Book another slot to run a fine-tune.',
        'post',
      ),
    );
    const { user } = renderStudio({ plugins, nav: studentNav, path: '/finetune/new' });

    const form = await screen.findByRole('form', { name: 'New fine-tune run' });
    await user.type(within(form).getByRole('textbox', { name: 'Run name' }), 'late-run');
    await user.type(within(form).getByRole('textbox', { name: 'Dataset' }), 'y3/headlines');
    await user.click(within(form).getByRole('button', { name: 'Start run' }));

    expect(await within(form).findByRole('alert')).toHaveTextContent('Your booking on S3 ended at 10:30 UTC');
  });

  it('explains_that_a_run_needs_a_booking', async () => {
    server.use(serveApi('/api/finetune/run-options', { ...options, bookings: [] }));
    renderStudio({ plugins, nav: studentNav, path: '/finetune/new' });

    expect(await screen.findByRole('heading', { name: 'You have no booking to run in' })).toBeInTheDocument();
    expect(screen.getByText(/Research fine-tune runs start only inside a GPU booking you hold/)).toBeInTheDocument();
    expect(within(screen.getByRole('main')).getByRole('link', { name: 'Book a GPU' })).toHaveAttribute('href', '/research');
  });

  it('suggests_aidaptiv_for_a_model_too_large_for_the_gpu_and_sends_the_dataset_columns', async () => {
    let sent: NewRun | undefined;
    server.use(
      serveApi('/api/finetune/run-options', withAidaptiv),
      serveApi(`/api/finetune/runs/${runId}`, { ...detail, engine: 'aidaptiv', booking_id: null }),
      http.post('*/api/finetune/runs', async ({ request }) => {
        sent = (await request.json()) as NewRun;
        return HttpResponse.json({ id: runId }, { status: 201 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: studentNav, path: '/finetune/new' });

    const form = await screen.findByRole('form', { name: 'New fine-tune run' });
    expect(within(form).getByRole('radio', { name: 'Standard (GPU only)' })).toBeChecked();
    expect(within(form).queryByRole('status')).not.toBeInTheDocument();
    await user.selectOptions(within(form).getByRole('combobox', { name: 'Base model' }), 'meta-llama/Llama-3.1-8B');
    expect(within(form).getByRole('status')).toHaveTextContent('needs about 28 GB to train, more than the 24 GB');
    expect(within(form).getByRole('combobox', { name: 'Template' })).not.toHaveTextContent('Full fine-tune');
    await user.click(within(form).getByRole('button', { name: 'Use aiDAPTIV' }));

    expect(within(form).getByRole('radio', { name: 'aiDAPTIV (GPU + SSD offload, for large models)' })).toBeChecked();
    expect(within(form).queryByRole('combobox', { name: 'Booking' })).not.toBeInTheDocument();
    expect(within(form).getByText(/3 of 4 places free right now/)).toBeInTheDocument();
    await user.type(within(form).getByRole('textbox', { name: 'Run name' }), 'llama-8b-full');
    await user.type(within(form).getByRole('textbox', { name: 'Dataset' }), 'faculty/qa-pairs.jsonl');
    await user.selectOptions(within(form).getByRole('combobox', { name: 'Template' }), 'full');
    expect(within(form).queryByRole('combobox', { name: 'LoRA rank' })).not.toBeInTheDocument();
    await user.click(within(form).getByText('Dataset columns'));
    const question = within(form).getByRole('textbox', { name: 'Question column' });
    await user.clear(question);
    await user.type(question, 'prompt');
    await user.click(within(form).getByRole('button', { name: 'Start run' }));

    expect(await screen.findByRole('heading', { name: 'headlines-lora-2' })).toBeInTheDocument();
    expect(sent).toEqual({
      name: 'llama-8b-full',
      engine: 'aidaptiv',
      template: 'full',
      base_model: 'meta-llama/Llama-3.1-8B',
      dataset: 'faculty/qa-pairs.jsonl',
      lora_rank: 16,
      epochs: 3,
      data: { strategy: 'qa', question_key: 'prompt', answer_key: 'answer' },
    });
  });

  it('lists_datasets_copied_to_the_cluster_and_says_when_every_place_is_taken', async () => {
    server.use(
      serveApi('/api/finetune/run-options', {
        ...withAidaptiv,
        aidaptiv: { slice_memory_gib: 24, free_slots: 0, total_slots: 6, templates: ['lora', 'full'] },
      }),
      serveApi('/api/datasets/datasets', {
        datasets: [
          { slug: 'quiz-answers', name: 'Quiz answers', version: 2, hidden: false, aidaptiv: { marked: true } },
          { slug: 'private-notes', name: 'Private notes', version: 1, hidden: false, aidaptiv: { marked: false } },
        ],
      }),
    );
    renderStudio({ plugins, nav: studentNav, path: '/finetune/new' });

    const form = await screen.findByRole('form', { name: 'New fine-tune run' });
    expect(within(form).getByText(/All 6 places are in use/)).toBeInTheDocument();
    await waitFor(() => {
      expect([...form.querySelectorAll('datalist option')].map((option) => option.getAttribute('value'))).toEqual([
        'studio/quiz-answers/v2',
      ]);
    });
  });

  it('starts_on_aidaptiv_when_the_researcher_holds_no_booking', async () => {
    server.use(serveApi('/api/finetune/run-options', { ...withAidaptiv, bookings: [] }));
    renderStudio({ plugins, nav: studentNav, path: '/finetune/new' });

    const form = await screen.findByRole('form', { name: 'New fine-tune run' });
    expect(within(form).getByRole('radio', { name: 'Standard (GPU only)' })).toBeDisabled();
    expect(within(form).getByText(/Needs a booking\. Book a GPU first/)).toBeInTheDocument();
    expect(within(form).getByRole('radio', { name: 'aiDAPTIV (GPU + SSD offload, for large models)' })).toBeChecked();
    expect(within(form).getByText(/The run waits until a GPU share is free/)).toBeInTheDocument();
  });
});

describe('fine-tune run', () => {
  it('shows_the_step_and_loss_of_an_aidaptiv_run', async () => {
    server.use(
      serveApi(`/api/finetune/runs/${runId}`, {
        ...detail,
        engine: 'aidaptiv',
        booking_id: null,
        offload_claim: 'finetune-offload-slot-2',
        metrics: [
          { metric: 'training_loss', value: 1.25, recorded_at: '2026-12-01T09:20:00Z' },
          { metric: 'training_step', value: 30, recorded_at: '2026-12-01T09:20:00Z' },
        ],
      }),
    );
    renderStudio({ plugins, nav: studentNav, path: `/finetune/runs/${runId}` });

    expect(await screen.findByRole('heading', { name: 'Training progress' })).toBeInTheDocument();
    expect(screen.getByText('1.2500')).toBeInTheDocument();
    expect(screen.getByText('30')).toBeInTheDocument();
    expect(screen.getByText('aiDAPTIV (GPU + SSD)')).toBeInTheDocument();
    expect(screen.queryByRole('table', { name: 'GPU readings' })).not.toBeInTheDocument();
  });

  it('shows_the_readings_the_job_specification_and_artefacts', async () => {
    server.use(serveApi(`/api/finetune/runs/${runId}`, detail));
    renderStudio({ plugins, nav: studentNav, path: `/finetune/runs/${runId}` });

    const readings = await screen.findByRole('table', { name: 'GPU readings' });
    const [, reading] = within(readings).getAllByRole('row');
    expect(reading).toHaveTextContent('21.5 GiB');
    expect(reading).toHaveTextContent('87%');
    expect(screen.getByText(/are listed here when the run finishes/)).toBeInTheDocument();
    expect(screen.getByText(/"kind": "Job"/)).toBeInTheDocument();
    expect(screen.getByText('LoRA on meta-llama/Llama-3.2-1B')).toBeInTheDocument();
    expect(screen.getByText('y3/amazon_reviews_polarity')).toBeInTheDocument();
  });

  it('lists_the_artefacts_of_a_finished_run', async () => {
    server.use(
      serveApi(`/api/finetune/runs/${runId}`, {
        ...detail,
        state: 'succeeded',
        finished_at: '2026-12-01T09:40:00Z',
        artefacts: [{ kind: 'adapter', location: `/artefacts/finetune/${runId}/adapter` }],
      }),
    );
    renderStudio({ plugins, nav: studentNav, path: `/finetune/runs/${runId}` });

    const artefacts = await screen.findByRole('table', { name: 'Files from this run' });
    expect(artefacts).toHaveTextContent(`Adapter weights/artefacts/finetune/${runId}/adapter`);
    expect(screen.queryByRole('button', { name: 'Stop and keep checkpoints' })).not.toBeInTheDocument();
  });

  it('stops_a_live_run_and_says_checkpoints_are_kept', async () => {
    let stopped = false;
    server.use(
      http.get(`*/api/finetune/runs/${runId}`, () =>
        HttpResponse.json({ ...detail, state: stopped ? 'stopped' : 'running' }),
      ),
      http.post(`*/api/finetune/runs/${runId}/stop`, () => {
        stopped = true;
        return new HttpResponse(null, { status: 204 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: studentNav, path: `/finetune/runs/${runId}` });

    await user.click(await screen.findByRole('button', { name: 'Stop and keep checkpoints' }));
    expect(stopped).toBe(false);
    await user.click(within(await screen.findByRole('dialog', { name: 'Stop headlines-lora-2?' })).getByRole('button', { name: 'Stop the run' }));

    expect(await screen.findByText('Stopped headlines-lora-2. Checkpoints written so far are kept.')).toBeInTheDocument();
    expect(stopped).toBe(true);
  });

  it('says_when_the_run_is_not_one_of_yours', async () => {
    server.use(
      failApi(
        `/api/finetune/runs/${runId}`,
        404,
        'None of your fine-tune runs has that id. Open the run from your list of runs.',
      ),
    );
    renderStudio({ plugins, nav: studentNav, path: `/finetune/runs/${runId}` });

    expect(await screen.findByRole('alert')).toHaveTextContent('None of your fine-tune runs has that id.');
  });
});
