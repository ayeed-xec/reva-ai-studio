import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it } from 'vitest';
import type { ShellNav } from '../../api/client';
import { failApi, holdApi, serveApi } from '../../mocks/handlers';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import type { GradedSubmission, GradingAssignment, MyAssignment, MySubmission } from './api';

const assignmentId = '0193a5d2-7c4e-7a10-9f00-00000000a001';
const submissionId = '0193a5d2-7c4e-7a10-9f00-00000000c001';
const labId = '0193a5d2-7c4e-7a10-9f00-00000000b001';

const studentNav: ShellNav = {
  person: { display_name: 'Aarav Sharma', roles: ['Student'] },
  sections: [{ title: 'Learn', entries: [{ plugin: 'grading', path: '/grading', label: 'Grades' }] }],
};

const facultyNav: ShellNav = {
  person: { display_name: 'Priya Nair', roles: ['Faculty'] },
  sections: [
    { title: 'Evaluation', entries: [{ plugin: 'grading', path: '/grading/review', label: 'Notebook grading' }] },
  ],
};

const head = {
  assignment_id: assignmentId,
  lab_id: labId,
  batch_id: '0193a5d2-7c4e-7a10-9f00-00000000e001',
  due_at: '2026-12-14T09:00:00Z',
  title: 'Lab 4 · Baseline classifier',
  time_limit_seconds: 120,
  points_possible: 3,
  released_at: '2026-12-07T10:00:00Z',
};

const graded: MySubmission = {
  id: submissionId,
  submitted_at: '2026-12-07T09:00:00Z',
  late: false,
  state: 'graded',
  detail: null,
  score: { points: 2, points_possible: 3 },
  has_executed_notebook: true,
};

const reviewed: GradedSubmission = {
  id: submissionId,
  student_id: '0193a5d2-7c4e-7a10-9f00-00000000d001',
  student_name: 'Aarav Sharma',
  submitted_at: '2026-12-07T09:00:00Z',
  late: false,
  state: 'graded',
  points_from_checks: 1,
  points: 1,
  points_possible: 3,
  adjusted: false,
  assignment_id: assignmentId,
  graded_at: '2026-12-07T09:01:00Z',
  detail: null,
  has_executed_notebook: true,
  checks: [
    { name: 'trains_model', points: 2, passed: false, message: 'AssertionError: model was never fitted' },
    { name: 'reports_accuracy', points: 1, passed: true, message: '' },
  ],
  feedback: {
    first_failing_check: {
      position: 1,
      name: 'trains model',
      message: 'model was never fitted',
      hint: null,
      text: 'Check 1, trains model: model was never fitted.',
    },
    crash: null,
  },
  adjustments: [],
};

const overview: GradingAssignment = { ...head, released_at: null, students: 1, enrolled: 42, waiting: 0 };

function myAssignment(latest: MySubmission | null): MyAssignment {
  return { ...head, extension: null, latest };
}

describe('student grades', () => {
  it('lists_each_assignment_with_its_latest_state_and_released_score', async () => {
    server.use(serveApi('/api/grading/my/assignments', { assignments: [myAssignment(graded)] }));
    renderStudio({ plugins, nav: studentNav, path: '/grading' });

    const table = await screen.findByRole('table', { name: 'Graded assignments' });
    const row = within(table).getAllByRole('row')[1];
    expect(row).toHaveTextContent('Lab 4 · Baseline classifier');
    expect(row).toHaveTextContent('Graded');
    expect(row).toHaveTextContent('2 / 3');
  });

  it('says_when_no_assignment_has_grading', async () => {
    server.use(serveApi('/api/grading/my/assignments', { assignments: [] }));
    renderStudio({ plugins, nav: studentNav, path: '/grading' });

    expect(await screen.findByRole('heading', { name: 'No graded assignments yet' })).toBeInTheDocument();
  });

  it('shows_loading_while_the_assignments_are_fetched', async () => {
    server.use(holdApi('/api/grading/my/assignments'));
    renderStudio({ plugins, nav: studentNav, path: '/grading' });

    expect(await screen.findByText('Loading your assignments')).toBeInTheDocument();
  });

  it('shows_the_released_checks_and_why_the_score_was_changed', async () => {
    server.use(
      serveApi(`/api/grading/my/assignments/${assignmentId}`, {
        assignment: head,
        submissions: [graded],
        result: {
          submission_id: submissionId,
          checks: reviewed.checks,
          adjustments: [{ points: 2, reason: 'Dataset path in the bundle was wrong.', at: '2026-12-07T09:30:00Z' }],
        },
      }),
    );
    renderStudio({ plugins, nav: studentNav, path: `/grading/assignments/${assignmentId}` });

    const checks = await screen.findByRole('table', { name: 'Check results' });
    expect(within(checks).getAllByRole('row')[1]).toHaveTextContent('model was never fitted');
    expect(screen.getByText(/Dataset path in the bundle was wrong\./)).toBeInTheDocument();
    expect(screen.getByText('Score 2 / 3')).toBeInTheDocument();
  });

  it('explains_a_run_that_exceeded_the_time_limit', async () => {
    const timedOut: MySubmission = {
      ...graded,
      state: 'timed_out',
      score: null,
      detail: 'The notebook was still running when the 120-second time limit passed.',
    };
    server.use(
      serveApi(`/api/grading/my/assignments/${assignmentId}`, {
        assignment: { ...head, released_at: null },
        submissions: [timedOut],
        result: null,
      }),
    );
    renderStudio({ plugins, nav: studentNav, path: `/grading/assignments/${assignmentId}` });

    expect(await screen.findByText('Exceeded time limit')).toBeInTheDocument();
    expect(screen.getByText(/120-second time limit passed/)).toBeInTheDocument();
  });

  it('uploads_the_chosen_notebook_and_confirms_it', async () => {
    let received: unknown;
    server.use(
      serveApi(`/api/grading/my/assignments/${assignmentId}`, { assignment: head, submissions: [], result: null }),
      http.post(`*/api/grading/my/assignments/${assignmentId}/submissions`, async ({ request }) => {
        received = await request.json();
        return HttpResponse.json({ id: submissionId, state: 'queued' }, { status: 202 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: studentNav, path: `/grading/assignments/${assignmentId}` });
    const notebook = new File([JSON.stringify({ nbformat: 4, cells: [] })], 'lab4.ipynb');

    await user.upload(await screen.findByLabelText('Notebook file'), notebook);
    await user.click(screen.getByRole('button', { name: 'Submit notebook' }));

    expect(await screen.findByText(/Submitted lab4\.ipynb for Lab 4/)).toBeInTheDocument();
    expect(received).toEqual({ nbformat: 4, cells: [] });
  });

  it('refuses_a_file_that_is_not_a_notebook_before_uploading_it', async () => {
    server.use(
      serveApi(`/api/grading/my/assignments/${assignmentId}`, { assignment: head, submissions: [], result: null }),
    );
    const { user } = renderStudio({ plugins, nav: studentNav, path: `/grading/assignments/${assignmentId}` });

    await user.upload(await screen.findByLabelText('Notebook file'), new File(['%PDF-1.7'], 'report.ipynb'));
    await user.click(screen.getByRole('button', { name: 'Submit notebook' }));

    expect(await screen.findByText(/This file is not a Jupyter notebook/)).toBeInTheDocument();
  });
});

describe('faculty review', () => {
  const review = {
    assignment: overview,
    submissions: [
      {
        id: submissionId,
        student_id: reviewed.student_id,
        student_name: 'Aarav Sharma',
        submitted_at: '2026-12-07T09:00:00Z',
        state: 'graded',
        points_from_checks: 1,
        points: 1,
        points_possible: 3,
        adjusted: false,
      },
    ],
  };

  it('lists_assignments_with_how_many_students_submitted', async () => {
    server.use(serveApi('/api/grading/assignments', { assignments: [overview] }));
    renderStudio({ plugins, nav: facultyNav, path: '/grading/review' });

    const table = await screen.findByRole('table', { name: 'Assignments with grading' });
    expect(within(table).getAllByRole('row')[1]).toHaveTextContent('Not released');
  });

  it('changes_a_score_only_with_a_reason', async () => {
    let received: unknown;
    server.use(
      serveApi(`/api/grading/assignments/${assignmentId}/submissions`, review),
      serveApi(`/api/grading/submissions/${submissionId}`, reviewed),
      http.post(`*/api/grading/submissions/${submissionId}/override`, async ({ request }) => {
        received = await request.json();
        return HttpResponse.json({ ...reviewed, points: 3, adjusted: true });
      }),
    );
    const { user } = renderStudio({ plugins, nav: facultyNav, path: `/grading/review/${assignmentId}` });

    await user.click(await screen.findByRole('button', { name: 'Review Aarav Sharma' }));
    await user.type(await screen.findByLabelText('New points, out of 3'), '3');
    await user.click(screen.getByRole('button', { name: 'Change score' }));
    expect(await screen.findByText(/the reason is kept with the audit record/)).toBeInTheDocument();

    await user.type(screen.getByLabelText('Reason'), 'Dataset path in the bundle was wrong.');
    await user.click(screen.getByRole('button', { name: 'Change score' }));

    expect(await screen.findByText('Aarav Sharma now has 3 / 3.')).toBeInTheDocument();
    expect(received).toEqual({ points: 3, reason: 'Dataset path in the bundle was wrong.' });
  });

  it('releases_the_grades_to_students', async () => {
    let released = false;
    server.use(
      serveApi(`/api/grading/assignments/${assignmentId}/submissions`, review),
      http.post(`*/api/grading/assignments/${assignmentId}/release`, () => {
        released = true;
        return HttpResponse.json({ ...overview, released_at: '2026-12-07T11:00:00Z' });
      }),
    );
    const { user } = renderStudio({ plugins, nav: facultyNav, path: `/grading/review/${assignmentId}` });

    await user.click(await screen.findByRole('button', { name: 'Release grades' }));

    expect(await screen.findByText(/are released to students/)).toBeInTheDocument();
    expect(released).toBe(true);
  });

  it('offers_the_marks_as_a_csv_download', async () => {
    server.use(serveApi(`/api/grading/assignments/${assignmentId}/submissions`, review));
    renderStudio({ plugins, nav: facultyNav, path: `/grading/review/${assignmentId}` });

    expect(await screen.findByRole('link', { name: 'Export marks CSV' })).toHaveAttribute(
      'href',
      `/api/grading/assignments/${assignmentId}/grades.csv`,
    );
  });

  it('shows_denied_when_the_server_refuses_a_student', async () => {
    server.use(failApi('/api/grading/assignments', 403, 'grading.review is required'));
    renderStudio({ plugins, nav: studentNav, path: '/grading/review' });

    expect(await screen.findByRole('heading', { name: 'You do not have access to this page' })).toBeInTheDocument();
  });

  it('offers_retry_when_the_submissions_cannot_be_loaded', async () => {
    server.use(failApi(`/api/grading/assignments/${assignmentId}/submissions`, 503, 'The database is not answering.'));
    renderStudio({ plugins, nav: facultyNav, path: `/grading/review/${assignmentId}` });

    expect(await screen.findByRole('alert')).toHaveTextContent('The database is not answering.');
  });
});
