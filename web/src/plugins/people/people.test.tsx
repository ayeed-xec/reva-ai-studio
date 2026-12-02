import { screen, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import { failApi, holdApi, serveApi } from '../../mocks/handlers';
import { r0AdminNav, r0FacultyNav, r0StudentNav } from '../../mocks/navigation';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';

const path = '/admin/users';

describe('users and roles', () => {
  it('lists_each_user_with_roles_batches_and_how_they_sign_in', async () => {
    renderStudio({ plugins, nav: r0AdminNav, path });

    const table = await screen.findByRole('table', { name: 'Studio users' });
    const rows = within(table).getAllByRole('row').slice(1);
    expect(rows).toHaveLength(2);
    expect(rows[0]).toHaveTextContent('Aarav Sharma');
    expect(rows[0]).toHaveTextContent('Student');
    expect(rows[0]).toHaveTextContent('Year 3 Batch 1');
    expect(rows[0]).toHaveTextContent('REVA account');
    expect(rows[1]).toHaveTextContent('lab.admin');
    expect(rows[1]).toHaveTextContent('—');
  });

  it('shows_each_held_role_on_its_own_tab_with_a_count', async () => {
    const { user } = renderStudio({ plugins, nav: r0AdminNav, path });

    const tabs = await screen.findByRole('tablist', { name: 'Users by role' });
    expect(within(tabs).getAllByRole('tab').map((tab) => tab.textContent)).toEqual([
      'All (2)',
      'Admin (1)',
      'Student (1)',
    ]);

    await user.click(within(tabs).getByRole('tab', { name: 'Admin (1)' }));
    const admins = screen.getByRole('table', { name: 'Studio users: Admin' });
    const rows = within(admins).getAllByRole('row').slice(1);
    expect(rows).toHaveLength(1);
    expect(rows[0]).toHaveTextContent('Lakshmi Anand');
  });

  it('shows_role_names_and_never_a_permission_key', async () => {
    renderStudio({ plugins, nav: r0AdminNav, path });

    await screen.findByRole('table', { name: 'Studio users' });
    expect(screen.queryByText(/\b(chat|people|labs|grading|roles)\.[a-z_]+\b/)).not.toBeInTheDocument();
  });

  it('shows_loading_while_the_users_are_fetched', async () => {
    server.use(holdApi('/api/people/users'));
    renderStudio({ plugins, nav: r0AdminNav, path });

    expect(await screen.findByText('Loading the users')).toBeInTheDocument();
  });

  it('says_when_nobody_has_signed_in', async () => {
    server.use(serveApi('/api/people/users', { users: [] }));
    renderStudio({ plugins, nav: r0AdminNav, path });

    expect(await screen.findByRole('heading', { name: 'Nobody has signed in yet' })).toBeInTheDocument();
  });

  it('offers_retry_when_the_list_cannot_be_loaded', async () => {
    server.use(failApi('/api/people/users', 503, 'The database is not answering.'));
    renderStudio({ plugins, nav: r0AdminNav, path });

    expect(await screen.findByRole('alert')).toHaveTextContent('The database is not answering.');
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument();
  });

  it.each([
    ['student', r0StudentNav],
    ['faculty', r0FacultyNav],
  ])('denies_a_%s', async (_, nav) => {
    renderStudio({ plugins, nav, path });

    expect(await screen.findByRole('heading', { name: 'You do not have access to this page' })).toBeInTheDocument();
    expect(screen.queryByRole('table')).not.toBeInTheDocument();
  });

  it('shows_denied_when_the_server_refuses', async () => {
    server.use(failApi('/api/people/users', 403, 'people.list_users is required'));
    renderStudio({ plugins, nav: r0AdminNav, path });

    expect(await screen.findByRole('heading', { name: 'You do not have access to this page' })).toBeInTheDocument();
  });
});
