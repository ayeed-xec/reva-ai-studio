import { screen, within } from '@testing-library/react';
import { beforeEach, describe, expect, it } from 'vitest';
import type { ShellNav } from '../../api/client';
import { failApi, holdApi, serveApi } from '../../mocks/handlers';
import { r0StudentNav } from '../../mocks/navigation';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import type { CohortSummary } from './api';

const priya = { id: '0190d1a0-0000-7000-8000-0000000000f1', display_name: 'Priya Nair', role: 'teacher' as const, until: null };
const ravi = { id: '0190d1a0-0000-7000-8000-0000000000f2', display_name: 'Ravi Kumar', role: 'teacher' as const, until: null };

const batch: CohortSummary = {
  id: '0190d1a0-0000-7000-8000-0000000000b1',
  name: 'Year 3 Batch 1',
  programme: 'CSE AIML',
  year_of_study: 3,
  enrolled: 1,
  faculty: [priya, ravi],
};

const facultyNav: ShellNav = {
  person: { display_name: 'Priya Nair', roles: ['Faculty'] },
  sections: [{ title: 'Teaching', entries: [{ plugin: 'people', path: '/batches', label: 'My batches' }] }],
};

describe('my batches', () => {
  beforeEach(() => {
    server.use(
      serveApi('/api/people/teaching/cohorts', { cohorts: [batch] }),
      serveApi(`/api/people/teaching/cohorts/${batch.id}`, {
        cohort: batch,
        enrolments: [{ roll_number: 'R23CS0101', display_name: 'Diya Patel', email: 'diya.patel@example.edu' }],
      }),
    );
  });

  it('lists_the_batches_the_faculty_member_teaches', async () => {
    renderStudio({ plugins, nav: facultyNav, path: '/batches' });

    const table = await screen.findByRole('table', { name: 'My batches' });
    const rows = within(table).getAllByRole('row').slice(1);
    expect(rows).toHaveLength(1);
    expect(rows[0]).toHaveTextContent('Year 3 Batch 1');
    expect(rows[0]).toHaveTextContent('Priya Nair, Ravi Kumar');
  });

  it('opens_the_roster_of_a_batch', async () => {
    const { user } = renderStudio({ plugins, nav: facultyNav, path: '/batches' });

    await user.click(await screen.findByRole('link', { name: 'Year 3 Batch 1' }));

    expect(await screen.findByRole('heading', { level: 1, name: 'Year 3 Batch 1' })).toBeInTheDocument();
    expect(screen.getByText('CSE AIML · Year 3 · 1 student · Taught by Priya Nair, Ravi Kumar')).toBeInTheDocument();
    const students = screen.getByRole('table', { name: 'Students in Year 3 Batch 1' });
    expect(within(students).getAllByRole('cell').map((cell) => cell.textContent)).toEqual([
      'R23CS0101',
      'Diya Patel',
      'diya.patel@example.edu',
    ]);
  });

  it('shows_loading_while_the_batches_are_fetched', async () => {
    server.use(holdApi('/api/people/teaching/cohorts'));
    renderStudio({ plugins, nav: facultyNav, path: '/batches' });

    expect(await screen.findByText('Loading your batches')).toBeInTheDocument();
  });

  it('says_when_no_batch_is_assigned_yet', async () => {
    server.use(serveApi('/api/people/teaching/cohorts', { cohorts: [] }));
    renderStudio({ plugins, nav: facultyNav, path: '/batches' });

    expect(await screen.findByRole('heading', { name: 'You are not assigned to any batch yet' })).toBeInTheDocument();
  });

  it('offers_retry_when_the_batches_cannot_be_loaded', async () => {
    server.use(failApi('/api/people/teaching/cohorts', 503, 'The people records could not be read or saved.'));
    renderStudio({ plugins, nav: facultyNav, path: '/batches' });

    expect(await screen.findByRole('alert')).toHaveTextContent('The people records could not be read or saved.');
  });

  it('denies_a_batch_the_faculty_member_does_not_teach', async () => {
    server.use(
      failApi(
        `/api/people/teaching/cohorts/${batch.id}`,
        403,
        'You are not assigned to this batch. If you teach it, ask the AI Lab administrators to assign you.',
      ),
    );
    renderStudio({ plugins, nav: facultyNav, path: `/batches/${batch.id}` });

    expect(await screen.findByRole('heading', { name: 'You do not have access to this page' })).toBeInTheDocument();
    expect(screen.queryByRole('table')).not.toBeInTheDocument();
  });

  it('denies_a_student', async () => {
    renderStudio({ plugins, nav: r0StudentNav, path: '/batches' });

    expect(await screen.findByRole('heading', { name: 'You do not have access to this page' })).toBeInTheDocument();
    expect(screen.queryByRole('table')).not.toBeInTheDocument();
  });
});
