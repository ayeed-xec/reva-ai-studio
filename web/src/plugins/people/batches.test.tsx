import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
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
        { plugin: 'people', path: '/admin/users', label: 'Users' },
        { plugin: 'people', path: '/admin/batches', label: 'Batches' },
      ],
    },
  ],
};

const classList = 'roll_number,name,email\nR23CS0103,Arjun Gowda,arjun.gowda@example.edu\n';

function report(overrides: Partial<RosterReport>): RosterReport {
  return { rows: 1, added: 1, updated: 0, unchanged: 0, not_in_file: 2, errors: [], ...overrides };
}

describe('admin batches', () => {
  beforeEach(() => {
    server.use(
      serveApi('/api/people/cohorts', { cohorts: [batch, unstaffed] }),
      serveApi(`/api/people/cohorts/${batch.id}`, roster),
      serveApi('/api/people/faculty', { faculty: [priya, ravi] }),
    );
  });

  it('lists_each_batch_with_its_size_and_faculty', async () => {
    renderStudio({ plugins, nav: adminNav, path: '/admin/batches' });

    const table = await screen.findByRole('table', { name: 'Batches' });
    const first = within(table).getByRole('row', { name: /Year 3 Batch 1/ });
    const second = within(table).getByRole('row', { name: /Year 2 Batch 4/ });
    expect(within(first).getAllByRole('cell').map((cell) => cell.textContent)).toEqual([
      'Year 3 Batch 1',
      'CSE AIML',
      '3',
      '2',
      'Priya Nair',
    ]);
    expect(second).toHaveTextContent('No faculty');
    expect(within(first).getByRole('link', { name: 'Year 3 Batch 1' })).toHaveAttribute(
      'href',
      `/admin/batches/${batch.id}`,
    );
  });

  it('says_when_there_are_no_batches_yet', async () => {
    server.use(serveApi('/api/people/cohorts', { cohorts: [] }));
    renderStudio({ plugins, nav: adminNav, path: '/admin/batches' });

    expect(await screen.findByRole('heading', { name: 'No batches yet' })).toBeInTheDocument();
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

    const form = await screen.findByRole('form', { name: 'New batch' });
    await user.type(within(form).getByLabelText('Name'), 'Year 2 Batch 4');
    await user.type(within(form).getByLabelText('Programme'), 'CSE AIDS');
    await user.selectOptions(within(form).getByLabelText('Year of study'), 'Year 2');
    await user.click(within(form).getByRole('button', { name: 'Create batch' }));

    expect(await screen.findByRole('heading', { level: 1, name: 'Year 2 Batch 4' })).toBeInTheDocument();
    expect(sent).toEqual({ name: 'Year 2 Batch 4', programme: 'CSE AIDS', year_of_study: 2 });
    expect(screen.getByText('Created Year 2 Batch 4. Import its class list next.')).toBeInTheDocument();
    expect(screen.getByRole('heading', { name: 'No students in this batch yet' })).toBeInTheDocument();
  });

  it('shows_why_a_batch_could_not_be_created', async () => {
    server.use(
      failApi('/api/people/cohorts', 409, 'A batch named Year 3 Batch 1 already exists. Choose another name.', 'post'),
    );
    const { user } = renderStudio({ plugins, nav: adminNav, path: '/admin/batches' });

    const form = await screen.findByRole('form', { name: 'New batch' });
    await user.type(within(form).getByLabelText('Name'), 'Year 3 Batch 1');
    await user.type(within(form).getByLabelText('Programme'), 'CSE AIML');
    await user.click(within(form).getByRole('button', { name: 'Create batch' }));

    expect(
      await within(form).findByText('A batch named Year 3 Batch 1 already exists. Choose another name.'),
    ).toBeInTheDocument();
  });

  it('shows_a_batch_with_its_students_and_faculty', async () => {
    renderStudio({ plugins, nav: adminNav, path: `/admin/batches/${batch.id}` });

    expect(await screen.findByRole('heading', { level: 1, name: 'Year 3 Batch 1' })).toBeInTheDocument();
    expect(screen.getByText('CSE AIML · Year 3 · 2 students')).toBeInTheDocument();
    const students = screen.getByRole('table', { name: 'Students in Year 3 Batch 1' });
    expect(within(students).getAllByRole('row')).toHaveLength(3);
    expect(within(screen.getByRole('list', { name: 'Faculty teaching Year 3 Batch 1' })).getByText('Priya Nair')).toBeInTheDocument();
  });

  it('assigns_a_faculty_member_who_does_not_teach_the_batch_yet', async () => {
    let assigned = '';
    server.use(
      http.put('*/api/people/cohorts/:cohort/faculty/:faculty', ({ params }) => {
        assigned = String(params.faculty);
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
    await user.click(within(form).getByRole('button', { name: 'Assign' }));

    expect(await screen.findByText('Ravi Kumar now teaches Year 3 Batch 1.')).toBeInTheDocument();
    expect(assigned).toBe(ravi.id);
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

    expect(await screen.findByText('Priya Nair no longer teaches Year 3 Batch 1.')).toBeInTheDocument();
    expect(removed).toBe(priya.id);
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
    await user.click(screen.getByRole('button', { name: 'Check file' }));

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
    await user.click(screen.getByRole('button', { name: 'Check file' }));
    expect(
      await screen.findByText('1 row read: 1 to add, 0 to update, 0 already enrolled as shown.'),
    ).toBeInTheDocument();
    expect(screen.getByText('2 students enrolled in this batch are not in this file; importing keeps them enrolled.', { exact: false })).toBeInTheDocument();
    await user.click(screen.getByRole('button', { name: 'Import class list' }));

    expect(await screen.findByText('Imported class.csv into Year 3 Batch 1: 1 added, 0 updated.')).toBeInTheDocument();
    expect(sent).toEqual([{ csv: classList }, { csv: classList }]);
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
    await user.click(screen.getByRole('button', { name: 'Check file' }));

    expect(
      await screen.findByText('Nothing to import: every student in this file is already enrolled as shown.'),
    ).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Import class list' })).toBeDisabled();
  });

  it('denies_a_student', async () => {
    renderStudio({ plugins, nav: r0StudentNav, path: '/admin/batches' });

    expect(await screen.findByRole('heading', { name: 'You do not have access to this page' })).toBeInTheDocument();
    expect(screen.queryByRole('table')).not.toBeInTheDocument();
  });
});
