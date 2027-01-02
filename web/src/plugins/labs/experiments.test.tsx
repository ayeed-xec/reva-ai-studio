import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it, vi } from 'vitest';
import type { ShellNav } from '../../api/client';
import { serveApi } from '../../mocks/handlers';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import type { LabDetail } from './api';
import type { LabExperiment, LabExperimentList } from './experimentsApi';

const facultyNav: ShellNav = {
  person: { display_name: 'Priya Nair', roles: ['Faculty'] },
  sections: [
    { title: null, entries: [{ plugin: 'home', path: '/', label: 'Home' }] },
    { title: 'Teaching', entries: [{ plugin: 'labs', path: '/teaching/labs', label: 'Labs' }] },
  ],
};

const studentNav: ShellNav = {
  person: { display_name: 'Diya Patel', roles: ['Student'] },
  sections: [{ title: 'Learn', entries: [{ plugin: 'labs', path: '/labs', label: 'My labs' }] }],
};

const labId = '00000000-0000-7000-8000-000000000051';
const priya = { id: '00000000-0000-7000-8000-0000000000f1', display_name: 'Priya Nair', role: 'lead' as const, until: null };
const leadRights = ['labs.author', 'labs.manage_team', 'labs.publish', 'people.list_faculty'];
const editorPath = `/teaching/labs/${labId}`;
const base = `*/api/labs/labs/${labId}/versions`;

const taught = { id: '00000000-0000-7000-8000-000000000041', name: 'Year 3 Batch 2', programme: null, year_of_study: 3, enrolled: 40, faculty: [] };

function renderLead(path: string) {
  server.use(
    serveApi('/api/auth/me', {
      id: priya.id,
      display_name: priya.display_name,
      roles: ['Faculty'],
      permissions: ['labs.create', ...leadRights],
      everywhere: ['labs.create'],
      labs: [{ id: labId, permissions: leadRights }],
      batches: [],
    }),
    serveApi('/api/people/faculty', { faculty: [] }),
    http.get(/\/api\/people\/(teaching\/)?cohorts$/, () => HttpResponse.json({ cohorts: [taught] })),
  );
  return renderStudio({ plugins, nav: facultyNav, path });
}

function lab(versions: LabDetail['versions']): LabDetail {
  return {
    id: labId,
    slug: 'G21',
    title: 'Iris classifier',
    summary: '',
    versions,
    assignments: [],
    team: [priya],
    library: null,
    trials: [],
  };
}

const manifest = { rung: 'class_model' as const, runtime: 'browser' as const, memory_mb: null, input_tokens: 512, output_tokens: 128 };
const files = ['checks.py', 'notebook.ipynb'];

const train: LabExperiment = {
  id: '00000000-0000-7000-8000-0000000000e1',
  position: 0,
  title: 'Train',
  aim: 'Fit a classifier.',
  instructions: 'Fit and report accuracy.',
  required_names: ['train_model', 'accuracy'],
  device: 'gpu',
  minutes: 40,
  dataset_id: 'iris',
  marks: 10,
  ai_help: 'hints',
  has_solution: true,
  has_checks: true,
  has_draft: false,
  measured: { seconds: 75, memory_mb: 30000, at: '2027-01-10T04:00:00Z' },
  planning: { memory_with_margin_mb: 36000, slots_per_student: null, seats: 0, memory_too_high: true },
};

const plot: LabExperiment = {
  ...train,
  id: '00000000-0000-7000-8000-0000000000e2',
  position: 1,
  title: 'Plot',
  device: 'cpu',
  minutes: 10,
  has_solution: false,
  has_checks: false,
  has_draft: true,
  measured: null,
  planning: null,
};

function listOf(experiments: LabExperiment[], readiness: Partial<LabExperimentList['readiness']> = {}): LabExperimentList {
  return {
    experiments,
    readiness: { trial_passed: false, seats: null, warnings: [], ...readiness },
    changes: null,
  };
}

describe('lab builder experiments', () => {
  it('lists_experiments_with_their_trial_measurement_and_warns_when_memory_is_too_high', async () => {
    server.use(
      serveApi(`/api/labs/labs/${labId}`, lab([{ number: 1, manifest, published_at: null, files }])),
      serveApi(`/api/labs/labs/${labId}/versions/1/experiments`, listOf([train], {
        warnings: ['Train needs about 36000 MB of GPU memory with the safety margin, more than one GPU share.'],
      })),
    );
    renderLead(`${editorPath}?step=content`);

    const table = await screen.findByRole('table', { name: 'Experiments' });
    const row = within(table).getByRole('row', { name: /Train/ });
    expect(within(row).getByText('GPU')).toBeInTheDocument();
    expect(within(row).getByText('75 s, 30000 MB GPU memory')).toBeInTheDocument();
    expect(within(row).getByText('Memory too high')).toBeInTheDocument();
    expect(within(row).getByText('Hints and explanations only')).toBeInTheDocument();
    const before = screen.getByRole('region', { name: 'Before booking' });
    expect(within(before).getByText('No passing trial yet')).toBeInTheDocument();
    expect(within(before).getByRole('alert')).toHaveTextContent('Train needs about 36000 MB');
  });

  it('shows_the_seats_the_planner_allows_once_the_trial_passed', async () => {
    server.use(
      serveApi(`/api/labs/labs/${labId}`, lab([{ number: 1, manifest, published_at: null, files }])),
      serveApi(`/api/labs/labs/${labId}/versions/1/experiments`, listOf([
        { ...train, measured: { seconds: 75, memory_mb: 9000, at: '2027-01-10T04:00:00Z' }, planning: { memory_with_margin_mb: 10800, slots_per_student: 2, seats: 16, memory_too_high: false } },
      ], { trial_passed: true, seats: 16 })),
    );
    renderLead(`${editorPath}?step=content`);

    const before = await screen.findByRole('region', { name: 'Before booking' });
    expect(within(before).getByText('Trial passed')).toBeInTheDocument();
    expect(within(before).getByText('The measured GPU memory allows 16 students on the lab GPUs at once.')).toBeInTheDocument();
  });

  it('adds_an_experiment_with_its_names_device_minutes_and_ai_help', async () => {
    let posted: unknown;
    server.use(
      serveApi(`/api/labs/labs/${labId}`, lab([{ number: 1, manifest, published_at: null, files }])),
      serveApi(`/api/labs/labs/${labId}/versions/1/experiments`, listOf([])),
      http.post(`${base}/1/experiments`, async ({ request }) => {
        posted = await request.json();
        return HttpResponse.json(train, { status: 201 });
      }),
    );
    const { user } = renderLead(`${editorPath}?step=content`);

    await user.click(await screen.findByRole('button', { name: 'New experiment' }));
    const form = screen.getByRole('form', { name: 'New experiment' });
    await user.type(within(form).getByRole('textbox', { name: 'Title' }), 'Train');
    await user.type(within(form).getByRole('textbox', { name: 'Required function and result names' }), 'train_model, accuracy');
    await user.selectOptions(within(form).getByRole('combobox', { name: 'Runs on' }), 'gpu');
    await user.clear(within(form).getByRole('spinbutton', { name: 'Minutes' }));
    await user.type(within(form).getByRole('spinbutton', { name: 'Minutes' }), '40');
    await user.selectOptions(within(form).getByRole('combobox', { name: 'AI help' }), 'off');
    await user.click(within(form).getByRole('button', { name: 'Add experiment' }));

    await screen.findByRole('button', { name: 'New experiment' });
    expect(posted).toMatchObject({
      title: 'Train',
      required_names: ['train_model', 'accuracy'],
      device: 'gpu',
      minutes: 40,
      ai_help: 'off',
    });
  });

  it('shows_the_ai_draft_for_review_and_accepts_it_only_when_the_mentor_does', async () => {
    let decided: unknown;
    server.use(
      serveApi(`/api/labs/labs/${labId}`, lab([{ number: 1, manifest, published_at: null, files }])),
      serveApi(`/api/labs/labs/${labId}/versions/1/experiments`, listOf([plot])),
      serveApi(`/api/labs/labs/${labId}/versions/1/experiments/${plot.id}/draft`, {
        solution: 'accuracy = 0.97\n',
        checks: 'def check_accuracy(points=2):\n    assert True\n',
        drafted_at: '2027-01-10T04:00:00Z',
      }),
      http.put(`${base}/1/experiments/${plot.id}/draft`, async ({ request }) => {
        decided = await request.json();
        return new HttpResponse(null, { status: 204 });
      }),
    );
    const { user } = renderLead(`${editorPath}?step=content`);

    const review = await screen.findByRole('region', { name: 'AI draft for Plot' });
    expect(await within(review).findByText(/accuracy = 0\.97/)).toBeInTheDocument();
    expect(within(review).getByText(/def check_accuracy/)).toBeInTheDocument();
    expect(decided).toBeUndefined();
    await user.click(within(review).getByRole('button', { name: 'Accept the draft' }));

    await vi.waitFor(() => {
      expect(decided).toEqual({ accept: true });
    });
  });

  it('asks_for_a_trial_or_an_acknowledgement_before_publishing_and_then_links_to_the_timetable', async () => {
    let posted: unknown;
    server.use(
      serveApi(`/api/labs/labs/${labId}`, lab([{ number: 1, manifest, published_at: null, files }])),
      serveApi(`/api/labs/labs/${labId}/versions/1/experiments`, listOf([train])),
      http.post(`${base}/1/assignments`, async ({ request }) => {
        posted = await request.json();
        return HttpResponse.json({ id: 'a1', capacity: 'ready' }, { status: 201 });
      }),
    );
    const { user } = renderLead(`${editorPath}?step=publish`);

    const form = await screen.findByRole('form', { name: 'Publish' });
    expect(await within(form).findByText('Run a trial of this version and let every check pass before publishing.')).toBeInTheDocument();
    const publish = within(form).getByRole('button', { name: 'Publish to Year 3 Batch 2' });
    expect(publish).toBeDisabled();
    await user.click(within(form).getByRole('checkbox', { name: 'Publish without a passing trial run' }));
    await user.click(publish);

    expect(await within(form).findByRole('link', { name: 'Timetable and booking' })).toHaveAttribute('href', '/timetable');
    expect(posted).toMatchObject({ cohort_id: taught.id, acknowledged_untested: true });
  });

  it('publishes_a_correction_and_lists_what_changed', async () => {
    let posted: unknown;
    server.use(
      serveApi(
        `/api/labs/labs/${labId}`,
        lab([
          { number: 2, manifest, published_at: null, files },
          { number: 1, manifest, published_at: '2027-01-05T04:00:00Z', files },
        ]),
      ),
      serveApi(`/api/labs/labs/${labId}/versions/2/experiments`, listOf([train], { trial_passed: true })),
      http.post(`${base}/2/corrections`, async ({ request }) => {
        posted = await request.json();
        return HttpResponse.json(
          {
            version: 2,
            from_version: 1,
            note: 'Longer training time',
            changes: [
              { title: 'Train', change: 'changed', fields: ['minutes'] },
              { title: 'Evaluate', change: 'added', fields: [] },
            ],
            moved_assignments: 1,
            at: '2027-01-12T04:00:00Z',
          },
          { status: 201 },
        );
      }),
    );
    const { user } = renderLead(`${editorPath}?step=publish`);

    const section = await screen.findByRole('region', { name: 'Publish as a correction' });
    await user.type(await within(section).findByRole('textbox', { name: 'What changed, in a sentence for students' }), 'Longer training time');
    await user.click(within(section).getByRole('button', { name: 'Publish as a correction' }));

    const summary = await within(section).findByRole('region', { name: 'What changed' });
    expect(within(summary).getByText('Train: changed minutes')).toBeInTheDocument();
    expect(within(summary).getByText('Evaluate: added')).toBeInTheDocument();
    expect(within(section).getByRole('link', { name: 'Timetable and booking' })).toHaveAttribute('href', '/timetable');
    expect(posted).toEqual({ note: 'Longer training time', acknowledged_untested: false });
  });
});

describe('student lab page', () => {
  it('shows_each_experiment_and_what_a_correction_changed', async () => {
    const assignment = '00000000-0000-7000-8000-0000000000a9';
    server.use(
      serveApi(`/api/labs/assigned/${assignment}`, {
        lab: {
          assignment_id: assignment,
          lab_id: labId,
          cohort_id: taught.id,
          batch_name: taught.name,
          status: 'not_started',
          slug: 'G21',
          title: 'Iris classifier',
          version: 2,
          rung: 'class_model',
          runtime: 'browser',
          opens_at: '2027-01-11T03:30:00Z',
          due_at: '2027-01-18T03:30:00Z',
          class_slot: null,
        },
        summary: '',
        manifest,
        files: ['notebook.ipynb'],
        experiments: [
          {
            position: 0,
            title: 'Train',
            aim: 'Fit a classifier.',
            instructions: 'Fit and report accuracy.',
            required_names: ['train_model', 'accuracy'],
            device: 'gpu',
            minutes: 50,
            dataset_id: 'iris',
            marks: 10,
            ai_help: 'hints',
          },
        ],
        changes: {
          version: 2,
          from_version: 1,
          note: 'Longer training time',
          changes: [{ title: 'Train', change: 'changed', fields: ['minutes'] }],
          moved_assignments: 1,
          at: '2027-01-12T04:00:00Z',
        },
      }),
    );
    renderStudio({ plugins, nav: studentNav, path: `/labs/${assignment}` });

    const experiments = await screen.findByRole('region', { name: 'Experiments' });
    expect(within(experiments).getByText('1. Train')).toBeInTheDocument();
    expect(within(experiments).getByText('GPU, 50 minutes, 10 marks, AI help: Hints and explanations only')).toBeInTheDocument();
    expect(within(experiments).getByText('Define: train_model, accuracy')).toBeInTheDocument();
    const corrected = screen.getByRole('region', { name: 'What changed' });
    expect(within(corrected).getByText('Train: changed minutes')).toBeInTheDocument();
    expect(screen.getByText('Your work is kept.')).toBeInTheDocument();
    expect(screen.queryByText(/solution/i)).not.toBeInTheDocument();
  });
});
