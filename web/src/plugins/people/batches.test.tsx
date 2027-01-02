import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import userEvent from '@testing-library/user-event';
import { beforeEach, describe, expect, it } from 'vitest';
import type { ShellNav } from '../../api/client';
import { failApi, serveApi } from '../../mocks/handlers';
import { r0StudentNav } from '../../mocks/navigation';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import type { CohortRoster, CohortSummary, RosterReport } from './api';

const priya = { id: '0190d1a0-0000-7000-8000-0000000000f1', display_name: 'Priya Nair', role: 'teacher' as const, until: null };
const ravi = { id: '0190d1a0-0000-7000-8000-0000000000f2', display_name: 'Ravi Kumar' };

const batch: CohortSummary = {
  id: '0190d1a0-0000-7000-8000-0000000000b1',
  name: 'Year 3 Batch 1',
  programme: 'CSE AIML',
  year_of_study: 3,
  enrolled: 2,
  faculty: [priya],
};

const unstaffed: CohortSummary = {
  id: '0190d1a0-0000-7000-8000-0000000000b2',
  name: 'Year 2 Batch 4',
  programme: 'CSE AIDS',
  year_of_study: 2,
  enrolled: 0,
  faculty: [],
};

const roster: CohortRoster = {
  cohort: batch,
  enrolments: [
    { roll_number: 'R23CS0101', display_name: 'Diya Patel', email: 'diya.patel@example.edu' },
    { roll_number: 'R23CS0102', display_name: 'Sneha Kulkarni', email: 'sneha.kulkarni@example.edu' },
  ],
};

const adminNav: ShellNav = {
  person: { display_name: 'Lakshmi Anand', roles: ['Admin'] },
  sections: [
    {
      title: 'Administration',
      entries: [
        { plugin: 'people', path: '/admin/users', label: 'People' },
        { plugin: 'people', path: '/admin/batches', label: 'Batches' },
      ],
    },
  ],
};

const lab = { id: 'lab-1', slug: 'G21', title: 'LoRA on regional text', latest_version: 1, latest_published: true, assignments: 1, team: [] };
const labDetail = {
  id: lab.id,
  slug: lab.slug,
  title: lab.title,
  summary: '',
  versions: [],
  team: [],
  assignments: [
    { id: 'a1', version: 1, cohort_id: batch.id, capacity: 'ready', opens_at: '2999-01-01T03:30:00Z', due_at: '2999-01-08T03:30:00Z', class_slot: null },
  ],
};

const classList = 'roll_number,name,email\nR23CS0103,Arjun Gowda,arjun.gowda@example.edu\n';

function report(overrides: Partial<RosterReport>): RosterReport {
  return { rows: 1, added: 1, updated: 0, unchanged: 0, not_in_file: 2, errors: [], ...overrides };
}

function batchCard(name: string) {
  const card = screen.getByRole('link', { name }).closest('li');
  if (card === null) {
    throw new Error(`No card for ${name}`);
  }
  return card;
}

describe('admin batches', () => {
  beforeEach(() => {
    server.use(
      serveApi('/api/people/cohorts', { cohorts: [batch, unstaffed] }),
      serveApi(`/api/people/cohorts/${batch.id}`, roster),
      serveApi('/api/people/faculty', { faculty: [priya, ravi] }),
      serveApi('/api/labs/labs', { labs: [lab] }),
      serveApi(`/api/labs/labs/${lab.id}`, labDetail),
    );
  });

  it('lists_each_batch_with_its_students_teachers_and_labs', async () => {
    renderStudio({ plugins, nav: adminNav, path: '/admin/batches' });

    await screen.findByRole('list', { name: 'Batches' });
    const first = batchCard('Year 3 Batch 1');
    const second = batchCard('Year 2 Batch 4');
    expect(await within(first).findByText('1 lab has no lead')).toBeInTheDocument();
    expect(first).toHaveTextContent('Priya Nair');
    expect(first).toHaveTextContent('Students2');
    expect(first).toHaveTextContent('Labs1');
    expect(first).toHaveTextContent('Next dueTue, 8 Jan');
    expect(second).toHaveTextContent('No teacher');
    expect(second).toHaveTextContent('Labs0');
    expect(second).toHaveTextContent('Next dueNone');
    expect(within(first).getByRole('link', { name: 'Year 3 Batch 1' })).toHaveAttribute(
      'href',
      `/admin/batches/${batch.id}`,
    );
  });

  it('lets_an_admin_find_every_batch_without_a_teacher', async () => {
    const { user } = renderStudio({ plugins, nav: adminNav, path: '/admin/batches' });

    await user.click(await screen.findByRole('checkbox', { name: 'Show only batches with no teacher (1)' }));

    const table = screen.getByRole('list', { name: 'Batches' });
    expect(within(table).getAllByRole('listitem')).toHaveLength(1);
    expect(batchCard('Year 2 Batch 4')).toBeInTheDocument();
    expect(within(table).queryByText('Year 3 Batch 1')).not.toBeInTheDocument();
  });

  it('treats_a_batch_with_only_a_teaching_assistant_as_having_no_teacher', async () => {
    const assistant = { ...priya, role: 'teaching_assistant' as const };
    server.use(serveApi('/api/people/cohorts', { cohorts: [{ ...batch, faculty: [assistant] }] }));
    renderStudio({ plugins, nav: adminNav, path: '/admin/batches' });

    await screen.findByRole('list', { name: 'Batches' });
    const row = batchCard('Year 3 Batch 1');
    expect(row).toHaveTextContent('Priya Nair (Teaching assistant)');
    expect(row).toHaveTextContent('No teacher');
  });

  it('says_when_there_are_no_batches_yet', async () => {
    server.use(serveApi('/api/people/cohorts', { cohorts: [] }));
    renderStudio({ plugins, nav: adminNav, path: '/admin/batches' });

    expect(await screen.findByRole('heading', { name: 'No batches yet' })).toBeInTheDocument();
    await userEvent.click(screen.getByRole('button', { name: 'Create a batch' }));
    expect(screen.getByLabelText('Name')).toHaveFocus();
  });

  it('opens_a_new_batch_once_it_is_created', async () => {
    let sent: unknown = null;
    server.use(
      http.post('*/api/people/cohorts', async ({ request }) => {
        sent = await request.json();
        return HttpResponse.json(unstaffed, { status: 201 });
      }),
      serveApi(`/api/people/cohorts/${unstaffed.id}`, { cohort: unstaffed, enrolments: [] }),
    );
    const { user } = renderStudio({ plugins, nav: adminNav, path: '/admin/batches' });

    await user.click(await screen.findByRole('button', { name: 'New batch' }));
    const form = screen.getByRole('form', { name: 'New batch' });
    await user.type(within(form).getByLabelText('Name'), 'Year 2 Batch 4');
    await user.type(within(form).getByLabelText('Programme (optional)'), 'CSE AIDS');
    await user.selectOptions(within(form).getByLabelText('Year of study'), 'Year 2');
    await user.click(within(form).getByRole('button', { name: 'Create batch' }));

    expect(await screen.findByRole('heading', { level: 1, name: 'Year 2 Batch 4' })).toBeInTheDocument();
    expect(sent).toEqual({ name: 'Year 2 Batch 4', programme: 'CSE AIDS', year_of_study: 2 });
    expect(screen.getByText('Created Year 2 Batch 4. Import its class list next.')).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'No students yet' })).toBeInTheDocument();
  });

  it('creates_a_batch_without_a_programme', async () => {
    let sent: unknown = null;
    server.use(
      http.post('*/api/people/cohorts', async ({ request }) => {
        sent = await request.json();
        return HttpResponse.json({ ...unstaffed, programme: null }, { status: 201 });
      }),
      serveApi(`/api/people/cohorts/${unstaffed.id}`, { cohort: { ...unstaffed, programme: null }, enrolments: [] }),
    );
    const { user } = renderStudio({ plugins, nav: adminNav, path: '/admin/batches' });

    await user.click(await screen.findByRole('button', { name: 'New batch' }));
    const form = screen.getByRole('form', { name: 'New batch' });
    await user.type(within(form).getByLabelText('Name'), 'Elective: Data Ethics');
    await user.click(within(form).getByRole('button', { name: 'Create batch' }));

    expect(await screen.findByRole('heading', { level: 1, name: 'Year 2 Batch 4' })).toBeInTheDocument();
    expect(sent).toEqual({ name: 'Elective: Data Ethics', year_of_study: 1 });
  });

  it('shows_why_a_batch_could_not_be_created', async () => {
    server.use(
      failApi('/api/people/cohorts', 409, 'A batch named Year 3 Batch 1 already exists. Choose another name.', 'post'),
    );
    const { user } = renderStudio({ plugins, nav: adminNav, path: '/admin/batches' });

    await user.click(await screen.findByRole('button', { name: 'New batch' }));
    const form = screen.getByRole('form', { name: 'New batch' });
    await user.type(within(form).getByLabelText('Name'), 'Year 3 Batch 1');
    await user.type(within(form).getByLabelText('Programme (optional)'), 'CSE AIML');
    await user.click(within(form).getByRole('button', { name: 'Create batch' }));

    expect(
      await within(form).findByText('A batch named Year 3 Batch 1 already exists. Choose another name.'),
    ).toBeInTheDocument();
  });

  it('shows_a_batch_with_its_students_and_faculty', async () => {
    renderStudio({ plugins, nav: adminNav, path: `/admin/batches/${batch.id}` });

    expect(await screen.findByRole('heading', { level: 1, name: 'Year 3 Batch 1' })).toBeInTheDocument();
    expect(screen.getByText('CSE AIML, year 3, 2 students')).toBeInTheDocument();
    const students = screen.getByRole('table', { name: 'Students in Year 3 Batch 1' });
    expect(within(students).getAllByRole('row')).toHaveLength(3);
    expect(within(screen.getByRole('list', { name: 'Teachers of Year 3 Batch 1' })).getByText('Priya Nair')).toBeInTheDocument();
  });

  it('assigns_a_teaching_assistant_with_an_end_date', async () => {
    let assigned = '';
    let body: unknown = null;
    server.use(
      http.put('*/api/people/cohorts/:cohort/faculty/:faculty', async ({ params, request }) => {
        assigned = String(params.faculty);
        body = await request.json();
        return new HttpResponse(null, { status: 204 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: adminNav, path: `/admin/batches/${batch.id}` });

    const form = await screen.findByRole('form', { name: 'Assign faculty to Year 3 Batch 1' });
    const picker = within(form).getByLabelText('Faculty member');
    expect(within(picker).getAllByRole('option').map((option) => option.textContent)).toEqual([
      'Choose a faculty member',
      'Ravi Kumar',
    ]);
    await user.selectOptions(picker, 'Ravi Kumar');
    await user.selectOptions(within(form).getByLabelText('What will they do?'), 'teaching_assistant');
    await user.type(within(form).getByLabelText('Until (optional)'), '2027-04-30');
    await user.click(within(form).getByRole('button', { name: 'Add to this batch' }));

    expect(await screen.findByText('Ravi Kumar is now a teaching assistant of Year 3 Batch 1.')).toBeInTheDocument();
    expect(assigned).toBe(ravi.id);
    expect(body).toMatchObject({ role: 'teaching_assistant' });
    expect((body as { until: string }).until).toMatch(/^2027-04-(29|30)T/);
  });

  it('assigns_a_teacher_by_default', async () => {
    let body: unknown = null;
    server.use(
      http.put('*/api/people/cohorts/:cohort/faculty/:faculty', async ({ request }) => {
        body = await request.json();
        return new HttpResponse(null, { status: 204 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: adminNav, path: `/admin/batches/${batch.id}` });

    const form = await screen.findByRole('form', { name: 'Assign faculty to Year 3 Batch 1' });
    await user.selectOptions(within(form).getByLabelText('Faculty member'), 'Ravi Kumar');
    await user.click(within(form).getByRole('button', { name: 'Add to this batch' }));

    expect(await screen.findByText('Ravi Kumar is now a teacher of Year 3 Batch 1.')).toBeInTheDocument();
    expect(body).toEqual({ role: 'teacher', until: null });
  });

  it('shows_each_teacher_with_their_role_and_end_date', async () => {
    const substitute = { ...priya, id: 'sub', display_name: 'Meera Joshi', role: 'teaching_assistant' as const, until: '2027-04-30T10:00:00Z' };
    server.use(
      serveApi(`/api/people/cohorts/${batch.id}`, { cohort: { ...batch, faculty: [priya, substitute] }, enrolments: [] }),
    );
    renderStudio({ plugins, nav: adminNav, path: `/admin/batches/${batch.id}` });

    const list = await screen.findByRole('list', { name: 'Teachers of Year 3 Batch 1' });
    expect(within(list).getAllByRole('listitem')[0]).toHaveTextContent('Priya NairTeacher');
    expect(within(list).getAllByRole('listitem')[1]).toHaveTextContent('Meera JoshiTeaching assistantuntil 30 Apr');
  });

  it('removes_a_faculty_member_from_the_batch', async () => {
    let removed = '';
    server.use(
      http.delete('*/api/people/cohorts/:cohort/faculty/:faculty', ({ params }) => {
        removed = String(params.faculty);
        return new HttpResponse(null, { status: 204 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: adminNav, path: `/admin/batches/${batch.id}` });

    await user.click(await screen.findByRole('button', { name: 'Remove Priya Nair from Year 3 Batch 1' }));
    const dialog = await screen.findByRole('dialog', { name: 'Remove Priya Nair?' });
    expect(removed).toBe('');
    await user.click(within(dialog).getByRole('button', { name: 'Remove' }));

    expect(await screen.findByText('Priya Nair no longer teaches Year 3 Batch 1.')).toBeInTheDocument();
    expect(removed).toBe(priya.id);
  });

  it('removes_a_student_only_after_asking', async () => {
    let removed = '';
    server.use(
      http.delete('*/api/people/cohorts/:cohort/students/:roll', ({ params }) => {
        removed = String(params.roll);
        return new HttpResponse(null, { status: 204 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: adminNav, path: `/admin/batches/${batch.id}` });

    const students = await screen.findByRole('table', { name: 'Students in Year 3 Batch 1' });
    const first = within(students).getAllByRole('button', { name: /^Remove / })[0];
    if (first === undefined) {
      throw new Error('There is no student to remove.');
    }
    await user.click(first);
    const dialog = await screen.findByRole('dialog');
    expect(dialog).toHaveTextContent('Their notebooks, submissions and marks are kept.');
    expect(removed).toBe('');
    await user.click(within(dialog).getByRole('button', { name: 'Remove' }));

    expect(await screen.findByText(/is no longer in Year 3 Batch 1/)).toBeInTheDocument();
    expect(removed).not.toBe('');
  });

  it('the_dry_run_lists_rows_to_fix_and_keeps_import_disabled', async () => {
    let imported = false;
    server.use(
      http.post('*/api/people/cohorts/:cohort/roster/preview', () =>
        HttpResponse.json(
          report({
            rows: 2,
            errors: [{ line: 3, roll_number: 'R23CS0104', message: 'not-an-address is not an email address.' }],
          }),
        ),
      ),
      http.post('*/api/people/cohorts/:cohort/roster', () => {
        imported = true;
        return HttpResponse.json(report({}));
      }),
    );
    const { user } = renderStudio({ plugins, nav: adminNav, path: `/admin/batches/${batch.id}` });

    await user.upload(
      await screen.findByLabelText('Class list (CSV)'),
      new File([classList], 'class.csv', { type: 'text/csv' }),
    );

    const errors = await screen.findByRole('table', { name: 'Rows with errors' });
    expect(within(errors).getAllByRole('cell').map((cell) => cell.textContent)).toEqual([
      '3',
      'R23CS0104',
      'not-an-address is not an email address.',
    ]);
    expect(screen.getByText('1 row to fix')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Import class list' })).toBeDisabled();
    expect(imported).toBe(false);
  });

  it('checks_the_file_as_soon_as_it_is_chosen_and_offers_a_template', async () => {
    server.use(http.post('*/api/people/cohorts/:cohort/roster/preview', () => HttpResponse.json(report({}))));
    const { user } = renderStudio({ plugins, nav: adminNav, path: `/admin/batches/${batch.id}` });

    expect(await screen.findByRole('link', { name: 'Download CSV template' })).toHaveAttribute('download', 'class-list-template.csv');
    expect(screen.queryByRole('button', { name: 'Check file' })).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Import class list' })).toBeDisabled();
    await user.upload(screen.getByLabelText('Class list (CSV)'), new File([classList], 'class.csv', { type: 'text/csv' }));

    expect(await screen.findByRole('region', { name: 'Check result' })).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Import class list' })).toBeEnabled();
  });

  it('imports_the_class_list_after_a_clean_dry_run', async () => {
    const sent: unknown[] = [];
    server.use(
      http.post('*/api/people/cohorts/:cohort/roster/preview', async ({ request }) => {
        sent.push(await request.json());
        return HttpResponse.json(report({}));
      }),
      http.post('*/api/people/cohorts/:cohort/roster', async ({ request }) => {
        sent.push(await request.json());
        return HttpResponse.json(report({}));
      }),
    );
    const { user } = renderStudio({ plugins, nav: adminNav, path: `/admin/batches/${batch.id}` });

    await user.upload(
      await screen.findByLabelText('Class list (CSV)'),
      new File([classList], 'class.csv', { type: 'text/csv' }),
    );
    expect(
      await screen.findByText('1 row read: 1 new student, 0 students with changed details, 0 already enrolled as shown.'),
    ).toBeInTheDocument();
    expect(screen.getByText('2 students enrolled in this batch are not in this file; importing keeps them enrolled.', { exact: false })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Import class list' }));

    expect(await screen.findByText('Imported class.csv into Year 3 Batch 1: 1 new student, 0 updated.')).toBeInTheDocument();
    expect(sent).toEqual([{ csv: classList }, { csv: classList }]);
  });

  it('adds_one_student_as_a_quoted_row_and_shows_what_is_wrong_first', async () => {
    const sent: unknown[] = [];
    const answers = [
      report({ added: 0, errors: [{ line: 2, roll_number: 'R23', message: 'not-an-address is not an email address.' }] }),
      report({}),
    ];
    server.use(
      http.post('*/api/people/cohorts/:cohort/roster/preview', () => HttpResponse.json(answers.shift())),
      http.post('*/api/people/cohorts/:cohort/roster', async ({ request }) => {
        sent.push(await request.json());
        return HttpResponse.json(report({}));
      }),
    );
    const { user } = renderStudio({ plugins, nav: adminNav, path: `/admin/batches/${batch.id}` });

    await user.click(await screen.findByRole('button', { name: 'Add a student' }));
    const dialog = await screen.findByRole('dialog', { name: 'Add a student' });
    await user.type(within(dialog).getByLabelText('Roll number'), 'R23CS0103');
    await user.type(within(dialog).getByLabelText('Student name'), 'Gowda, Arjun');
    await user.type(within(dialog).getByLabelText('Email'), 'not-an-address');
    await user.click(within(dialog).getByRole('button', { name: 'Add student' }));
    expect(await within(dialog).findByRole('alert')).toHaveTextContent('not-an-address is not an email address.');
    expect(sent).toEqual([]);

    await user.clear(within(dialog).getByLabelText('Email'));
    await user.type(within(dialog).getByLabelText('Email'), 'arjun@example.edu');
    await user.click(within(dialog).getByRole('button', { name: 'Add student' }));
    expect(await screen.findByText('Gowda, Arjun is now in Year 3 Batch 1.')).toBeInTheDocument();
    expect(sent).toEqual([{ csv: 'roll_number,name,email\n"R23CS0103","Gowda, Arjun","arjun@example.edu"\n' }]);
  });

  it('says_when_the_file_changes_nothing', async () => {
    server.use(
      http.post('*/api/people/cohorts/:cohort/roster/preview', () =>
        HttpResponse.json(report({ added: 0, unchanged: 1, not_in_file: 0 })),
      ),
    );
    const { user } = renderStudio({ plugins, nav: adminNav, path: `/admin/batches/${batch.id}` });

    await user.upload(
      await screen.findByLabelText('Class list (CSV)'),
      new File([classList], 'class.csv', { type: 'text/csv' }),
    );

    expect(
      await screen.findByText('Nothing to import: every student in this file is already enrolled as shown.'),
    ).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Import class list' })).toBeDisabled();
  });

  it('denies_a_student', async () => {
    renderStudio({ plugins, nav: r0StudentNav, path: '/admin/batches' });

    expect(await screen.findByRole('heading', { name: 'You do not have access to this page' })).toBeInTheDocument();
    expect(screen.queryByRole('list', { name: 'Batches' })).not.toBeInTheDocument();
  });
});
