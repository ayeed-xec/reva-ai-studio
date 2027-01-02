import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it, vi } from 'vitest';
import { failApi } from '../../mocks/handlers';
import { r0FacultyNav } from '../../mocks/navigation';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import { accessNav, studio } from './access.fixtures';

const path = '/admin/access';

describe('role permissions', () => {
  it('is_read_only_until_an_admin_allows_changes', async () => {
    server.use(...studio().handlers);
    const { user } = renderStudio({ plugins, nav: accessNav, path });

    expect(await screen.findByRole('heading', { name: 'Role permissions', level: 1 })).toBeInTheDocument();
    await screen.findByRole('list', { name: 'Roles' });
    expect(screen.queryByRole('button', { name: 'New role' })).not.toBeInTheDocument();
    expect(screen.getByRole('link', { name: 'Open People' })).toHaveAttribute('href', '/admin/users');

    await user.click(screen.getByRole('button', { name: 'Allow changes' }));

    expect(screen.getByRole('button', { name: 'New role' })).toBeInTheDocument();
  });

  it('an_admin_creates_lab_assistant_gives_it_for_one_batch_until_a_date_and_finds_it_in_history', async () => {
    server.use(...studio().handlers);
    const { user } = renderStudio({ plugins, nav: accessNav, path });

    await user.click(await screen.findByRole('button', { name: 'Allow changes' }));

    await user.click(await screen.findByRole('button', { name: 'New role' }));
    await user.type(screen.getByRole('textbox', { name: 'Role name' }), 'Lab assistant');
    await user.selectOptions(screen.getByRole('combobox', { name: 'Start from' }), 'Teaching assistant');
    expect(screen.getByRole('combobox', { name: 'Applies to' })).toHaveValue('batch');
    expect(screen.getByRole('checkbox', { name: 'Review submissions and change scores' })).toBeChecked();
    await user.click(screen.getByRole('button', { name: 'Create role' }));
    expect(await screen.findByRole('button', { name: /^Lab assistant/ })).toBeInTheDocument();

    await user.click(screen.getByRole('tab', { name: 'People' }));
    await user.click(await screen.findByRole('button', { name: 'Give a role to Ravi Kumar' }));
    await user.selectOptions(screen.getByRole('combobox', { name: 'Role' }), 'Lab assistant (One batch)');
    await user.selectOptions(await screen.findByRole('combobox', { name: 'Which batch?' }), 'Batch 3');
    await user.type(screen.getByLabelText('Until (optional)'), '2099-04-30');
    await user.click(screen.getByRole('button', { name: 'Give role' }));
    expect(await screen.findByText(/Lab assistant, Batch 3, until 30 April 2099/)).toBeInTheDocument();

    await user.click(screen.getByRole('tab', { name: 'History' }));
    expect(
      await screen.findByText('Asha Rao gave Ravi Kumar the role Lab assistant for Batch 3 until 30 April 2099.'),
    ).toBeInTheDocument();
    expect(screen.getByText('Asha Rao created the role Lab assistant.')).toBeInTheDocument();
  });

  it('locks_built_in_roles_and_marks_them', async () => {
    server.use(...studio().handlers);
    const { user } = renderStudio({ plugins, nav: accessNav, path });

    await user.click(await screen.findByRole('button', { name: 'Allow changes' }));
    const list = await screen.findByRole('list', { name: 'Roles' });
    const admin = within(list).getByRole('button', { name: /^Admin/ });
    expect(admin).toHaveTextContent('Runs the studio.');
    expect(admin).toHaveTextContent('Whole studio');
    await vi.waitFor(() => {
      expect(admin).toHaveTextContent('1 person');
    });
    await user.click(admin);

    expect(admin).toHaveAttribute('aria-expanded', 'true');
    expect(within(list).getByText('Built-in roles are locked and cannot be changed.')).toBeInTheDocument();
    expect(within(list).getByText('Edit labs and make new versions')).toBeInTheDocument();
    expect(within(list).queryByRole('button', { name: 'Edit Admin' })).not.toBeInTheDocument();
  });

  it('offers_permissions_by_plain_group_and_marks_full_control', async () => {
    server.use(...studio().handlers);
    const { user } = renderStudio({ plugins, nav: accessNav, path });

    await user.click(await screen.findByRole('button', { name: 'Allow changes' }));

    await user.click(await screen.findByRole('button', { name: 'New role' }));

    const cluster = await screen.findByRole('group', { name: 'Cluster' });
    expect(within(cluster).getAllByText('Full control: only give this to administrators')).toHaveLength(3);
    expect(within(cluster).getByRole('checkbox', { name: /Full control of the GPU cluster: change workloads/ })).toBeInTheDocument();
    expect(screen.getByRole('group', { name: 'Teaching' })).toBeInTheDocument();
    expect(screen.queryByText(/\b(labs|grading|roles|clusterops)\.[a-z_]+\b/)).not.toBeInTheDocument();
  });

  it('greys_out_choices_that_cannot_apply_to_one_batch', async () => {
    server.use(...studio().handlers);
    const { user } = renderStudio({ plugins, nav: accessNav, path });

    await user.click(await screen.findByRole('button', { name: 'Allow changes' }));

    await user.click(await screen.findByRole('button', { name: 'New role' }));
    await user.selectOptions(await screen.findByRole('combobox', { name: 'Applies to' }), 'One batch');

    expect(screen.getByRole('checkbox', { name: 'Review submissions and change scores' })).toBeEnabled();
    expect(screen.getByRole('checkbox', { name: /^Change studio settings and the models students use/ })).toBeDisabled();
  });

  it('shows_the_one_sentence_refusal_when_a_role_cannot_be_created', async () => {
    server.use(
      http.post('*/api/access/roles', () =>
        HttpResponse.json(
          {
            code: 'permission_not_held',
            message: 'You can only give access you hold yourself. Ask the AI Lab administrators to make this change.',
          },
          { status: 403 },
        ),
      ),
      ...studio().handlers,
    );
    const { user } = renderStudio({ plugins, nav: accessNav, path });

    await user.click(await screen.findByRole('button', { name: 'Allow changes' }));

    await user.click(await screen.findByRole('button', { name: 'New role' }));
    await user.type(await screen.findByRole('textbox', { name: 'Role name' }), 'Lab assistant');
    await user.click(screen.getByRole('button', { name: 'Create role' }));

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'You can only give access you hold yourself. Ask the AI Lab administrators to make this change.',
    );
  });

  it('shows_the_last_admin_message_when_the_only_admin_role_is_removed', async () => {
    const { handlers, people } = studio();
    const lastAdmin = people.at(0)?.assignments.at(0);
    if (lastAdmin === undefined) {
      throw new Error('the fixture has no admin assignment');
    }
    lastAdmin.source = 'admin';
    server.use(
      http.delete('*/api/access/assignments/*', () =>
        HttpResponse.json(
          {
            code: 'last_admin',
            message: 'You are the last person who can manage roles. Give the Admin role to someone else first.',
          },
          { status: 409 },
        ),
      ),
      ...handlers,
    );
    const { user } = renderStudio({ plugins, nav: accessNav, path });

    await user.click(await screen.findByRole('button', { name: 'Allow changes' }));

    await user.click(await screen.findByRole('tab', { name: 'People' }));
    await user.click(await screen.findByRole('button', { name: 'Remove Admin from Asha Rao' }));
    expect(screen.queryByRole('alert')).not.toBeInTheDocument();
    await user.click(
      within(screen.getByRole('dialog', { name: 'Remove Admin from Asha Rao?' })).getByRole('button', { name: 'Remove role' }),
    );

    expect(await screen.findByRole('alert')).toHaveTextContent(
      'You are the last person who can manage roles. Give the Admin role to someone else first.',
    );
  });

  it('says_that_sign_in_roles_are_changed_in_the_directory', async () => {
    server.use(...studio().handlers);
    const { user } = renderStudio({ plugins, nav: accessNav, path });

    await user.click(await screen.findByRole('tab', { name: 'People' }));

    expect(await screen.findByText("Change this in REVA's directory.")).toBeInTheDocument();
    expect(screen.getByText('From REVA sign-in')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Remove Admin from Asha Rao' })).not.toBeInTheDocument();
  });

  it('counts_a_person_once_and_shortens_a_long_list_of_roles_until_asked', async () => {
    const { handlers, people, roles: everyRole } = studio();
    const admin = people.at(0);
    const held = admin?.assignments.at(0);
    if (admin === undefined || held === undefined) {
      throw new Error('the fixture has no admin assignment');
    }
    admin.assignments = ['a', 'b', 'c', 'd', 'e'].map((id) => ({ ...held, id }));
    for (const role of everyRole) {
      role.holders = 5;
    }
    server.use(...handlers);
    const { user } = renderStudio({ plugins, nav: accessNav, path });

    await vi.waitFor(() => {
      expect(screen.getByRole('button', { name: /^Admin/ })).toHaveTextContent('1 person');
    });
    await user.click(await screen.findByRole('tab', { name: 'People' }));
    const roles = await screen.findByRole('list', { name: 'Roles of Asha Rao' });
    expect(within(roles).getAllByRole('listitem')).toHaveLength(3);
    await user.click(screen.getByRole('button', { name: 'Show 2 more roles of Asha Rao' }));

    expect(within(roles).getAllByRole('listitem')).toHaveLength(5);
  });

  it('asks_before_an_unfinished_role_is_lost_by_changing_tab', async () => {
    server.use(...studio().handlers);
    const { user } = renderStudio({ plugins, nav: accessNav, path });

    await user.click(await screen.findByRole('button', { name: 'Allow changes' }));
    await user.click(await screen.findByRole('button', { name: 'New role' }));
    await user.type(await screen.findByRole('textbox', { name: 'Role name' }), 'Lab assistant');
    await user.click(screen.getByRole('tab', { name: 'People' }));
    await user.click(screen.getByRole('button', { name: 'Keep editing' }));
    expect(screen.getByRole('textbox', { name: 'Role name' })).toHaveValue('Lab assistant');

    await user.click(screen.getByRole('tab', { name: 'People' }));
    await user.click(screen.getByRole('button', { name: 'Leave without saving' }));
    expect(await screen.findByRole('list', { name: 'People and their roles' })).toBeInTheDocument();
  });

  it('finds_a_person_by_name_or_role', async () => {
    server.use(...studio().handlers);
    const { user } = renderStudio({ plugins, nav: accessNav, path });

    await user.click(await screen.findByRole('tab', { name: 'People' }));
    await user.type(await screen.findByRole('searchbox', { name: 'Find a person or a role' }), 'ravi');
    const list = screen.getByRole('list', { name: 'People and their roles' });
    expect(list).toHaveTextContent('Ravi Kumar');
    expect(list).not.toHaveTextContent('Asha Rao');

    await user.type(screen.getByRole('searchbox', { name: 'Find a person or a role' }), ' nobody');
    expect(screen.getByText('No person or role matches what you typed.')).toBeInTheDocument();
  });

  it('tells_a_first_time_admin_what_to_do_when_history_is_empty', async () => {
    server.use(...studio().handlers);
    const { user } = renderStudio({ plugins, nav: accessNav, path });

    await user.click(await screen.findByRole('tab', { name: 'History' }));

    expect(await screen.findByText('No changes yet')).toBeInTheDocument();
  });

  it('shows_a_retry_when_the_roles_cannot_be_read', async () => {
    server.use(failApi('/api/access/roles', 503, 'Roles could not be read or saved right now. Try again in a minute.'));
    renderStudio({ plugins, nav: accessNav, path });

    expect(await screen.findByText('The roles could not be loaded')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument();
  });

  it('shows_the_denied_state_to_someone_without_the_roles_permission', async () => {
    server.use(failApi('/api/access/roles', 403, 'Only people who manage roles can change them.'));
    renderStudio({ plugins, nav: { ...accessNav, person: r0FacultyNav.person }, path });

    expect(await screen.findByText('You do not have access to this page')).toBeInTheDocument();
  });
});
