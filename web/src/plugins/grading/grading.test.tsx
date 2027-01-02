import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { beforeEach, describe, expect, it } from 'vitest';
import type { ShellNav } from '../../api/client';
import { failApi, holdApi, serveApi } from '../../mocks/handlers';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import type { GradedSubmission, GradingAssignment, MyAssignment, MySubmission } from './api';

const assignmentId = '0193a5d2-7c4e-7a10-9f00-00000000a001';
const submissionId = '0193a5d2-7c4e-7a10-9f00-00000000c001';
const meeraId = '0193a5d2-7c4e-7a10-9f00-00000000b007';
const labId = '0193a5d2-7c4e-7a10-9f00-00000000b001';

const studentNav: ShellNav = {
  person: { display_name: 'Aarav Sharma', roles: ['Student'] },
  sections: [{ title: 'Learn', entries: [{ plugin: 'grading', path: '/grading', label: 'Grades' }] }],
};

const facultyNav: ShellNav = {
  person: { display_name: 'Priya Nair', roles: ['Faculty'] },
  sections: [
    { title: 'Teaching', entries: [{ plugin: 'grading', path: '/grading/review', label: 'Grading' }] },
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

const overview: GradingAssignment = {
  ...head,
  released_at: null,
  students: 1,
  enrolled: 42,
  waiting: 0,
  can_release: true,
  can_extend: true,
};

function myAssignment(latest: MySubmission | null): MyAssignment {
  return { ...head, extension: null, latest };
}

const className = 'Year 3 Batch 1 (AIML)';

function serveClasses() {
  return serveApi('/api/people/teaching/cohorts', {
    cohorts: [{ id: head.batch_id, name: className, programme: null, year_of_study: 3, enrolled: 30, faculty: [] }],
  });
}

function extensionsApi(mayManage: boolean, onGrant?: (student: string, body: unknown) => void) {
  return http.put(`*/api/grading/assignments/${assignmentId}/extensions/:student`, async ({ request, params }) => {
    if (!mayManage) {
      return HttpResponse.json(
        { code: 'extension_not_allowed', message: 'Only a teacher of this batch can give extensions.' },
        { status: 403 },
      );
    }
    const body = (await request.json()) as { reason: string; due_at: string };
    if (body.reason === '') {
      return HttpResponse.json({ code: 'invalid', message: 'Give a reason.' }, { status: 422 });
    }
    onGrant?.(String(params.student), body);
    return HttpResponse.json({
      student_id: String(params.student),
      student_name: 'Aarav Sharma',
      due_at: body.due_at,
      reason: body.reason,
      granted_by_name: 'Priya Nair',
    });
  });
}

describe('student grades', () => {
  it('lists_open_labs_that_are_not_graded_online_too', async () => {
    const openLab = {
      assignment_id: '0193a5d2-7c4e-7a10-9f00-00000000a002',
      cohort_id: head.batch_id,
      lab_id: labId,
      slug: 'G21',
      title: 'Kannada news classification',
      version: 1,
      rung: 'class_model',
      runtime: 'browser',
      opens_at: '2026-12-01T09:00:00Z',
      due_at: '2026-12-20T09:00:00Z',
      class_slot: null,
      batch_name: 'Year 3 Batch 1',
      status: 'not_started',
    };
    server.use(
      serveApi('/api/grading/my/assignments', { assignments: [myAssignment(graded)] }),
      serveApi('/api/labs/assigned', { labs: [openLab, { ...openLab, assignment_id: assignmentId, title: head.title }] }),
    );
    renderStudio({ plugins, nav: studentNav, path: '/grading' });

    const others = await screen.findByRole('list', { name: 'Other open labs' });
    const rows = within(others).getAllByRole('listitem');
    expect(rows).toHaveLength(1);
    expect(rows[0]).toHaveTextContent('Kannada news classification');
    expect(rows[0]).toHaveTextContent('Not graded online');
    expect(screen.getByRole('list', { name: 'Graded assignments' })).toHaveTextContent(head.title);
  });

  it('lists_each_assignment_with_its_latest_state_and_released_score', async () => {
    server.use(serveApi('/api/grading/my/assignments', { assignments: [myAssignment(graded)] }));
    renderStudio({ plugins, nav: studentNav, path: '/grading' });

    const table = await screen.findByRole('list', { name: 'Graded assignments' });
    const row = within(table).getAllByRole('listitem')[0];
    expect(row).toHaveTextContent('Lab 4 · Baseline classifier');
    expect(row).toHaveTextContent('Graded');
    expect(row).toHaveTextContent('2 / 3');
    expect(screen.getByRole('region', { name: 'My result so far' })).toHaveTextContent('2 of 3 points');
  });

  it('says_when_no_assignment_has_grading', async () => {
    server.use(serveApi('/api/grading/my/assignments', { assignments: [] }));
    renderStudio({ plugins, nav: studentNav, path: '/grading' });

    expect(await screen.findByRole('heading', { name: 'Nothing to submit yet' })).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Go to my labs' })).toHaveAttribute('href', '/labs');
  });

  it('links_each_assignment_back_to_its_notebook_and_marks_late_work', async () => {
    server.use(
      serveApi('/api/grading/my/assignments', {
        assignments: [{ ...myAssignment({ ...graded, late: true }), released_at: null }],
      }),
    );
    renderStudio({ plugins, nav: studentNav, path: '/grading' });

    const row = within(await screen.findByRole('list', { name: 'Graded assignments' })).getByRole('listitem');
    expect(within(row).getByRole('link', { name: /^Open notebook/ })).toHaveAttribute('href', `/notebooks/${labId}`);
    expect(within(row).getByRole('link', { name: /^Open Lab 4/ })).toHaveAttribute(
      'href',
      `/grading/assignments/${assignmentId}`,
    );
    expect(row).toHaveTextContent('Late');
    expect(row).not.toHaveTextContent('2 / 3');
    expect(row).toHaveTextContent('Submitted, waiting for grades to be released');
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
        extension: null,
        submissions: [graded],
        result: {
          submission_id: submissionId,
          checks: reviewed.checks,
          feedback: {
            first_failing_check: {
              position: 3,
              name: 'tokenizer output',
              message: 'expected 12 tokens, got 9',
              hint: 'Split on whitespace first.',
              text: 'Check 3, tokenizer output: expected 12 tokens, got 9. Hint: Split on whitespace first.',
            },
            crash: {
              cell: 6,
              error: 'NameError',
              message: "name 'df' is not defined",
              text: "Cell 6 stopped with NameError: name 'df' is not defined",
            },
          },
          adjustments: [{ points: 2, reason: 'Dataset path in the bundle was wrong.', at: '2026-12-07T09:30:00Z' }],
        },
      }),
    );
    renderStudio({ plugins, nav: studentNav, path: `/grading/assignments/${assignmentId}` });

    const checks = await screen.findByRole('table', { name: 'Check results' });
    expect(within(checks).getAllByRole('row')[1]).toHaveTextContent('model was never fitted');
    expect(screen.getByText(/Dataset path in the bundle was wrong\./)).toBeInTheDocument();
    expect(screen.getByText('Score 2 / 3')).toBeInTheDocument();
    const fix = screen.getByRole('note', { name: 'What to fix first' });
    expect(fix).toHaveTextContent("Cell 6 stopped with NameError: name 'df' is not defined");
    expect(fix).toHaveTextContent('Check 3, tokenizer output: expected 12 tokens, got 9. Hint: Split on whitespace first.');
    expect(screen.getByRole('button', { name: 'Submit again' })).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Open notebook' })).toHaveAttribute('href', `/notebooks/${labId}`);
    expect(screen.getByRole('link', { name: 'Back to the lab' })).toHaveAttribute('href', `/labs/${assignmentId}`);
  });

  it('hides_the_score_and_says_why_until_grades_are_released', async () => {
    server.use(
      serveApi(`/api/grading/my/assignments/${assignmentId}`, {
        assignment: { ...head, released_at: null },
        extension: null,
        submissions: [{ ...graded, score: null }],
        result: null,
      }),
    );
    renderStudio({ plugins, nav: studentNav, path: `/grading/assignments/${assignmentId}` });

    expect(await screen.findByText('Graded: your score is hidden until your instructor releases grades.')).toBeInTheDocument();
    expect(screen.getByText('Submitted, waiting for grades to be released')).toBeInTheDocument();
  });

  it('shows_a_personal_extension_and_a_late_badge', async () => {
    server.use(
      serveApi(`/api/grading/my/assignments/${assignmentId}`, {
        assignment: head,
        extension: { due_at: '2026-12-16T09:00:00Z', reason: 'Laptop repair' },
        submissions: [{ ...graded, late: true }],
        result: null,
      }),
    );
    renderStudio({ plugins, nav: studentNav, path: `/grading/assignments/${assignmentId}` });

    expect(await screen.findByText(/Your faculty gave you more time: Laptop repair/)).toBeInTheDocument();
    expect(screen.getAllByText('Late').length).toBeGreaterThan(0);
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
        extension: null,
        submissions: [timedOut],
        result: null,
      }),
    );
    renderStudio({ plugins, nav: studentNav, path: `/grading/assignments/${assignmentId}` });

    expect(await screen.findByText('Took too long to run')).toBeInTheDocument();
    expect(screen.getByText(/120-second time limit passed/)).toBeInTheDocument();
    expect(screen.getByText('Check for loops that never end, then submit again.')).toBeInTheDocument();
  });

  it('uploads_the_chosen_notebook_and_confirms_it', async () => {
    let received: unknown;
    server.use(
      serveApi(`/api/grading/my/assignments/${assignmentId}`, { assignment: head, extension: null, submissions: [], result: null }),
      http.post(`*/api/grading/my/assignments/${assignmentId}/submissions`, async ({ request }) => {
        received = await request.json();
        return HttpResponse.json({ id: submissionId, state: 'queued' }, { status: 202 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: studentNav, path: `/grading/assignments/${assignmentId}` });
    const notebook = new File([JSON.stringify({ nbformat: 4, cells: [] })], 'lab4.ipynb');

    await user.upload(await screen.findByLabelText(/^Your notebook/), notebook);
    await user.click(screen.getByRole('button', { name: 'Submit my work' }));

    expect(await screen.findByText(/Submitted lab4\.ipynb for Lab 4/)).toBeInTheDocument();
    expect(received).toEqual({ nbformat: 4, cells: [] });
  });

  it('asks_before_a_new_submission_replaces_a_released_score', async () => {
    let sent = 0;
    server.use(
      serveApi(`/api/grading/my/assignments/${assignmentId}`, { assignment: head, extension: null, submissions: [graded], result: null }),
      http.post(`*/api/grading/my/assignments/${assignmentId}/submissions`, () => {
        sent += 1;
        return HttpResponse.json({ id: submissionId, state: 'queued' }, { status: 202 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: studentNav, path: `/grading/assignments/${assignmentId}` });
    await user.upload(
      await screen.findByLabelText(/^Your notebook/),
      new File([JSON.stringify({ nbformat: 4, cells: [] })], 'lab4.ipynb'),
    );
    await user.click(screen.getByRole('button', { name: 'Submit again' }));
    const dialog = await screen.findByRole('dialog', { name: 'Replace your score of 2 / 3?' });
    expect(dialog).toHaveTextContent('it will be marked Late');
    expect(sent).toBe(0);
    await user.click(within(dialog).getByRole('button', { name: 'Submit again' }));
    expect(await screen.findByText(/Submitted lab4\.ipynb for Lab 4/)).toBeInTheDocument();
    expect(sent).toBe(1);
  });

  it('refuses_a_file_that_is_not_a_notebook_before_uploading_it', async () => {
    server.use(
      serveApi(`/api/grading/my/assignments/${assignmentId}`, { assignment: head, extension: null, submissions: [], result: null }),
    );
    const { user } = renderStudio({ plugins, nav: studentNav, path: `/grading/assignments/${assignmentId}` });

    await user.upload(await screen.findByLabelText(/^Your notebook/), new File(['%PDF-1.7'], 'report.ipynb'));
    await user.click(screen.getByRole('button', { name: 'Submit my work' }));

    expect(await screen.findByText(/This file is not a Jupyter notebook/)).toBeInTheDocument();
  });
});

describe('faculty review', () => {
  const submitted = {
    id: submissionId,
    student_id: reviewed.student_id,
    student_name: 'Aarav Sharma',
    submitted_at: '2026-12-07T09:00:00Z',
    late: false,
    state: 'graded',
    points_from_checks: 1,
    points: 1,
    points_possible: 3,
    adjusted: false,
  };
  const counted: GradingAssignment = { ...overview, students: 23, enrolled: 30, waiting: 2 };
  const review = {
    assignment: counted,
    submissions: [submitted],
    not_submitted: [
      { roll_number: '21CS007', display_name: 'Meera Pillai', email: 'meera@reva.edu.in', student_id: meeraId },
      { roll_number: '21CS009', display_name: 'Kiran Rao', email: 'kiran@reva.edu.in', student_id: null },
    ],
    extensions: [],
  };

  beforeEach(() => {
    server.use(
      serveClasses(),
      extensionsApi(true),
      serveApi('/api/labs/labs', { labs: [] }),
      serveApi(`/api/grading/submissions/${submissionId}`, reviewed),
    );
  });

  it('lists_assignments_with_how_many_students_submitted', async () => {
    server.use(serveApi('/api/grading/assignments', { assignments: [counted] }));
    renderStudio({ plugins, nav: facultyNav, path: '/grading/review' });

    expect((await screen.findAllByRole('link', { name: /^Download the marks of / }))[0]).toHaveAttribute(
      'href',
      expect.stringMatching(/^\/api\/grading\/batches\/[^/]+\/grades\.csv$/),
    );
    const work = await screen.findByRole('list', { name: 'To review' });
    const row = within(work).getByRole('listitem');
    expect(row).toHaveTextContent('Grades hidden from students');
    expect(row).toHaveTextContent('23 of 30');
    expect(row).toHaveTextContent('2 waiting to be graded');
    expect(row).toHaveTextContent(head.title);
    expect(await within(work).findByText(new RegExp(`^${className.replace(/[()]/g, '\\$&')}, due`))).toBeInTheDocument();
    expect(within(row).getByRole('link', { name: `Review ${head.title}` })).toHaveAttribute(
      'href',
      `/grading/review/${assignmentId}`,
    );
  });

  it('keeps_labs_without_submissions_in_their_own_list_with_the_topic', async () => {
    const quiet = { ...overview, assignment_id: 'quiet', title: 'The cat on the skateboard', students: 0 };
    const done = { ...overview, assignment_id: 'done', title: 'Half a laptop', released_at: '2026-12-08T09:00:00Z' };
    server.use(
      serveApi('/api/grading/assignments', { assignments: [quiet, counted, done] }),
      serveApi('/api/labs/labs', { labs: [{ id: labId, slug: 'G21' }] }),
    );
    renderStudio({ plugins, nav: facultyNav, path: '/grading/review' });

    const waiting = await screen.findByRole('list', { name: 'No submissions yet' });
    expect(within(waiting).getAllByRole('link')).toHaveLength(1);
    expect(within(waiting).getByRole('link', { name: /The cat on the skateboard/ })).toHaveAttribute(
      'href',
      '/grading/review/quiet',
    );
    expect(await within(waiting).findByText('Semantic search')).toBeInTheDocument();
    expect(screen.getByRole('list', { name: 'To review' })).not.toHaveTextContent('Half a laptop');
    expect(screen.getByRole('list', { name: 'Grades released' })).toHaveTextContent('Half a laptop');
  });

  it('names_every_batch_for_an_administrator_who_teaches_none', async () => {
    server.use(
      serveApi('/api/grading/assignments', { assignments: [counted] }),
      http.get('*/api/people/teaching/cohorts', () =>
        HttpResponse.json({ code: 'forbidden', message: 'No.' }, { status: 403 }),
      ),
      serveApi('/api/people/cohorts', {
        cohorts: [{ id: head.batch_id, name: className, programme: null, year_of_study: 3, enrolled: 30, faculty: [] }],
      }),
      serveApi('/api/auth/me', {
        id: '0190c4a2-3333-7000-8000-000000000001',
        display_name: 'Demo Admin',
        roles: ['Admin'],
        permissions: ['grading.review', 'people.manage_cohorts', 'shell.navigate'],
        everywhere: ['grading.review', 'people.manage_cohorts', 'shell.navigate'],
        labs: [],
        batches: [],
      }),
    );
    renderStudio({ plugins, nav: facultyNav, path: '/grading/review' });

    const work = await screen.findByRole('list', { name: 'To review' });
    expect(await within(work).findByText(new RegExp(`^${className.replace(/[()]/g, '\\$&')}, due`))).toBeInTheDocument();
  });

  it('points_to_the_lab_builder_when_nothing_is_published', async () => {
    server.use(serveApi('/api/grading/assignments', { assignments: [] }));
    renderStudio({ plugins, nav: facultyNav, path: '/grading/review' });

    expect(await screen.findByRole('heading', { name: 'Nothing to grade yet' })).toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Build and publish labs' })).toHaveAttribute('href', '/teaching/labs');
  });

  it('shows_submitted_of_enrolled_and_who_has_not_submitted', async () => {
    server.use(serveApi(`/api/grading/assignments/${assignmentId}/submissions`, review));
    renderStudio({ plugins, nav: facultyNav, path: `/grading/review/${assignmentId}` });

    expect(await screen.findByText('23 of 30')).toBeInTheDocument();
    expect(screen.getByText('Not submitted yet (2)')).toBeInTheDocument();
    expect(screen.getByRole('table', { name: 'Students who have not submitted', hidden: true })).toHaveTextContent(
      'Meera Pillai',
    );
  });

  it('marks_late_submissions_with_a_badge', async () => {
    server.use(
      serveApi(`/api/grading/assignments/${assignmentId}/submissions`, {
        ...review,
        submissions: [{ ...submitted, late: true }],
      }),
    );
    renderStudio({ plugins, nav: facultyNav, path: `/grading/review/${assignmentId}` });

    const students = await screen.findByRole('list', { name: 'Latest submission per student' });
    expect(within(students).getByRole('listitem')).toHaveTextContent('Late');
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

    await user.click(await screen.findByRole('button', { name: /^Review Aarav Sharma/ }));
    const points = await screen.findByLabelText('New points, out of 3');
    expect(points).toHaveValue(1);
    await user.clear(points);
    await user.type(points, '3');
    await user.click(screen.getByRole('button', { name: 'Change score' }));
    expect(await screen.findByText('Give the new points and a short reason.')).toBeInTheDocument();

    await user.type(screen.getByLabelText('Reason (the student will see this)'), 'Dataset path in the bundle was wrong.');
    await user.click(screen.getByRole('button', { name: 'Change score' }));

    expect(await screen.findByText('Aarav Sharma now has 3 / 3.')).toBeInTheDocument();
    expect(received).toEqual({ points: 3, reason: 'Dataset path in the bundle was wrong.' });
  });

  it('shows_why_a_check_failed_in_the_review_panel', async () => {
    server.use(
      serveApi(`/api/grading/assignments/${assignmentId}/submissions`, review),
      serveApi(`/api/grading/submissions/${submissionId}`, reviewed),
    );
    const { user } = renderStudio({ plugins, nav: facultyNav, path: `/grading/review/${assignmentId}` });

    await user.click(await screen.findByRole('button', { name: /^Review Aarav Sharma/ }));

    expect(await screen.findByRole('note', { name: 'What to fix first' })).toHaveTextContent(
      'Check 1, trains model: model was never fitted.',
    );
  });

  it('opens_the_first_student_and_moves_to_the_next_one', async () => {
    const second = { ...submitted, id: 'second', student_id: 'meera', student_name: 'Meera Pillai' };
    server.use(
      serveApi(`/api/grading/assignments/${assignmentId}/submissions`, { ...review, submissions: [submitted, second] }),
      serveApi('/api/grading/submissions/second', { ...reviewed, ...second }),
    );
    const { user } = renderStudio({ plugins, nav: facultyNav, path: `/grading/review/${assignmentId}` });

    expect(await screen.findByRole('region', { name: 'Aarav Sharma' })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Next student' }));
    expect(await screen.findByRole('region', { name: 'Meera Pillai' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: /^Review Meera Pillai/ })).toHaveAttribute('aria-pressed', 'true');
    expect(screen.queryByRole('button', { name: 'Next student' })).toBeNull();
  });

  it('finds_students_by_name_state_and_arrow_keys_and_steps_within_the_filter', async () => {
    const rows = Array.from({ length: 12 }, (_, index) => ({
      ...submitted,
      id: `row-${String(index)}`,
      student_id: `student-${String(index)}`,
      student_name: `Student ${String.fromCharCode(65 + index)}`,
      state: index === 3 || index === 7 ? ('stopped' as const) : ('graded' as const),
    }));
    server.use(
      serveApi(`/api/grading/assignments/${assignmentId}/submissions`, { ...review, submissions: rows }),
      http.get('*/api/grading/submissions/:id', ({ params }) =>
        HttpResponse.json({ ...reviewed, ...rows.find((row) => row.id === params.id) }),
      ),
    );
    const { user } = renderStudio({ plugins, nav: facultyNav, path: `/grading/review/${assignmentId}` });

    await user.selectOptions(await screen.findByLabelText('Show'), 'Stopped or too slow (2)');
    const list = screen.getByRole('list', { name: 'Latest submission per student' });
    expect(within(list).getAllByRole('listitem')).toHaveLength(2);
    expect(screen.getByRole('region', { name: 'Student D' })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Next student' }));
    expect(screen.getByRole('region', { name: 'Student H' })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Previous student' }));
    expect(screen.getByRole('region', { name: 'Student D' })).toBeInTheDocument();

    within(list).getByRole('button', { name: /^Review Student D/ }).focus();
    await user.keyboard('{ArrowDown}{Enter}');
    expect(screen.getByRole('region', { name: 'Student H' })).toBeInTheDocument();

    await user.type(screen.getByLabelText('Find a student'), 'zzz');
    expect(screen.getByText('No student matches.')).toBeInTheDocument();
  });

  it('asks_who_will_see_the_grades_before_releasing_them', async () => {
    let released = false;
    server.use(
      serveApi(`/api/grading/assignments/${assignmentId}/submissions`, review),
      http.post(`*/api/grading/assignments/${assignmentId}/release`, () => {
        released = true;
        return HttpResponse.json({ ...counted, released_at: '2026-12-07T11:00:00Z' });
      }),
    );
    const { user } = renderStudio({ plugins, nav: facultyNav, path: `/grading/review/${assignmentId}` });

    await user.click(await screen.findByRole('button', { name: 'Release grades' }));
    const dialog = await screen.findByRole('dialog', { name: 'Release grades for Lab 4 · Baseline classifier?' });
    expect(dialog).toHaveTextContent(`The 23 students in ${className} who submitted will see their score and feedback now.`);
    expect(dialog).toHaveTextContent('2 still waiting to be graded.');
    expect(released).toBe(false);

    await user.click(within(dialog).getByRole('button', { name: 'Cancel' }));
    expect(screen.queryByRole('dialog')).toBeNull();
    expect(released).toBe(false);

    await user.click(screen.getByRole('button', { name: 'Release grades' }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Release grades now' }));

    expect(await screen.findByText(/are released to students/)).toBeInTheDocument();
    expect(released).toBe(true);
  });

  it('gives_one_student_an_extension_from_a_dialog', async () => {
    let granted: { student: string; body: unknown } | undefined;
    server.use(
      serveApi(`/api/grading/assignments/${assignmentId}/submissions`, review),
      extensionsApi(true, (student, body) => {
        granted = { student, body };
      }),
    );
    const { user } = renderStudio({ plugins, nav: facultyNav, path: `/grading/review/${assignmentId}` });

    await user.click(await screen.findByRole('button', { name: 'Give extension to Aarav Sharma' }));
    const dialog = await screen.findByRole('dialog', { name: 'Give Aarav Sharma more time' });
    await user.click(within(dialog).getByRole('button', { name: 'Give extension' }));
    expect(await within(dialog).findByText('Choose the new due date and give a short reason.')).toBeInTheDocument();

    await user.type(within(dialog).getByLabelText('Reason (the student will see this)'), 'Laptop repair');
    await user.click(within(dialog).getByRole('button', { name: 'Give extension' }));

    expect(await screen.findByText(/Aarav Sharma can now submit until/)).toBeInTheDocument();
    expect(granted?.student).toBe(reviewed.student_id);
    expect(granted?.body).toMatchObject({ reason: 'Laptop repair' });
    expect(screen.queryByRole('dialog')).toBeNull();
  });

  it('lists_the_extensions_already_given', async () => {
    server.use(
      serveApi(`/api/grading/assignments/${assignmentId}/submissions`, {
        ...review,
        extensions: [
          {
            student_id: reviewed.student_id,
            student_name: 'Aarav Sharma',
            due_at: '2026-12-16T09:00:00Z',
            reason: 'Laptop repair',
            granted_by_name: 'Priya Nair',
          },
        ],
      }),
    );
    renderStudio({ plugins, nav: facultyNav, path: `/grading/review/${assignmentId}` });

    expect(await screen.findByRole('table', { name: 'Extensions given' })).toHaveTextContent('Laptop repair');
  });

  it('gives_an_extension_to_a_student_who_has_not_submitted', async () => {
    let granted: string | undefined;
    server.use(
      serveApi(`/api/grading/assignments/${assignmentId}/submissions`, review),
      extensionsApi(true, (student) => {
        granted = student;
      }),
    );
    const { user } = renderStudio({ plugins, nav: facultyNav, path: `/grading/review/${assignmentId}` });

    await user.click(await screen.findByText('Not submitted yet (2)'));
    const waiting = screen.getByRole('table', { name: 'Students who have not submitted' });
    expect(within(waiting).getByText('Not signed in yet')).toBeInTheDocument();
    await user.click(within(waiting).getByRole('button', { name: 'Give extension to Meera Pillai' }));
    const dialog = await screen.findByRole('dialog', { name: 'Give Meera Pillai more time' });
    await user.type(within(dialog).getByLabelText('Reason (the student will see this)'), 'Hospital visit');
    await user.click(within(dialog).getByRole('button', { name: 'Give extension' }));

    expect(await screen.findByText(/can now submit until/)).toBeInTheDocument();
    expect(granted).toBe(meeraId);
  });

  it('shows_a_teaching_assistant_no_release_or_extension_buttons', async () => {
    server.use(
      serveApi(`/api/grading/assignments/${assignmentId}/submissions`, {
        ...review,
        assignment: { ...counted, can_release: false, can_extend: false },
      }),
      serveApi(`/api/grading/submissions/${submissionId}`, reviewed),
      extensionsApi(false),
    );
    const { user } = renderStudio({ plugins, nav: facultyNav, path: `/grading/review/${assignmentId}` });

    await user.click(await screen.findByRole('button', { name: /^Review Aarav Sharma/ }));
    expect(await screen.findByRole('button', { name: 'Change score' })).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Release grades' })).toBeNull();
    expect(screen.queryByRole('button', { name: /Give extension/ })).toBeNull();
    expect(screen.getByText('A teacher of this batch releases the grades.')).toBeInTheDocument();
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
