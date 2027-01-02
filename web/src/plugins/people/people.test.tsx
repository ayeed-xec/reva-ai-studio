import { screen, within } from '@testing-library/react';
import { http, HttpResponse } from 'msw';
import { describe, expect, it } from 'vitest';
import { failApi, holdApi, serveApi } from '../../mocks/handlers';
import { r0AdminNav, r0FacultyNav, r0StudentNav } from '../../mocks/navigation';
import { users } from '../../mocks/r0';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';
import type { StudioRole } from './api';

const path = '/admin/users';
const aarav = '0b5e2a52-6f0e-4f43-9a51-3f1f1d0c8a01';
const lakshmi = '0b5e2a52-6f0e-4f43-9a51-3f1f1d0c8a02';
const studentAssignment = '0b5e2a52-6f0e-4f43-9a51-3f1f1d0c8c01';
const cohort = '0b5e2a52-6f0e-4f43-9a51-3f1f1d0c8d01';

function role(id: string, key: string, name: string, description: string): StudioRole {
  return { id, key, name, description, scope: 'global', builtin: true, permissions: [], holders: 1 };
}

const roles: StudioRole[] = [
  role('0b5e2a52-6f0e-4f43-9a51-3f1f1d0c8b04', 'admin', 'Admin', 'Runs the studio and decides who can do what.'),
  role('0b5e2a52-6f0e-4f43-9a51-3f1f1d0c8b02', 'faculty', 'Faculty', 'Builds labs and teaches classes.'),
  role('0b5e2a52-6f0e-4f43-9a51-3f1f1d0c8b01', 'student', 'Student', 'Opens labs and chats with the student model.'),
  role('0b5e2a52-6f0e-4f43-9a51-3f1f1d0c8b03', 'researcher', 'Researcher', 'Books GPUs and fine-tunes models.'),
  role('0b5e2a52-6f0e-4f43-9a51-3f1f1d0c8b05', 'management', 'Management', 'Reads platform insights.'),
];

function asAdmin() {
  const permissions = [
    'people.list_users',
    'people.manage_cohorts',
    'roles.view',
    'roles.manage',
    'gateway.configure',
    'clusterops.read',
    'clusterops.write',
  ];
  return [
    serveApi('/api/auth/me', {
      id: lakshmi,
      display_name: 'Lakshmi Anand',
      roles: ['Admin'],
      permissions,
      everywhere: permissions,
      labs: [],
      batches: [],
    }),
    serveApi('/api/access/roles', { roles }),
    serveApi('/api/access/assignments', {
      people: [
        {
          id: aarav,
          display_name: 'Aarav Sharma',
          assignments: [
            {
              id: studentAssignment,
              person: { id: aarav, display_name: 'Aarav Sharma' },
              role: { id: '0b5e2a52-6f0e-4f43-9a51-3f1f1d0c8b01', key: 'student', name: 'Student' },
              scope: null,
              source: 'system',
              granted_by: null,
              expires_at: null,
              created_at: '2026-11-20T08:15:00Z',
            },
          ],
        },
      ],
    }),
    serveApi('/api/gateway/access-keys/holders', { users: [aarav] }),
    serveApi('/api/clusterops/access/accounts', {
      accounts: [
        { user: aarav, username: 'aarav.sharma', on: true },
        { user: lakshmi, username: 'lab.admin', on: false },
      ],
    }),
    serveApi('/api/people/cohorts', {
      cohorts: [{ id: cohort, name: 'Year 3 Batch 1', programme: 'CSE AIML', year_of_study: 3, students: 0, faculty: [] }],
    }),
  ];
}

const aaravPath = `${path}?person=${aarav}`;
const lakshmiPath = `${path}?person=${lakshmi}`;

function setting(name: string) {
  const row = screen.getByRole('heading', { name, level: 3 }).parentElement?.parentElement;
  if (row === null || row === undefined) {
    throw new Error(`No setting named ${name}`);
  }
  return row;
}

describe('people', () => {
  it('lists_each_person_with_role_classes_and_last_sign_in', async () => {
    renderStudio({ plugins, nav: r0AdminNav, path });

    expect(await screen.findByRole('heading', { name: 'People', level: 1 })).toBeInTheDocument();
    const table = await screen.findByRole('list', { name: 'People' });
    const rows = within(table).getAllByRole('listitem');
    expect(rows).toHaveLength(2);
    expect(rows[0]).toHaveTextContent('Aarav Sharma');
    expect(rows[0]).toHaveTextContent('Student');
    expect(rows[0]).toHaveTextContent('Year 3 Batch 1');
    expect(rows[1]).toHaveTextContent('lab.admin');
    expect(rows[1]).toHaveTextContent('Never signed in');
  });

  it('opens_one_person_from_a_link_with_their_id', async () => {
    const { user } = renderStudio({ plugins, nav: r0AdminNav, path: `${path}?person=${aarav}` });

    expect(await screen.findByRole('heading', { name: 'Aarav Sharma', level: 1 })).toBeInTheDocument();
    expect(setting('Role')).toHaveTextContent('Student');
    expect(setting('Batches')).toHaveTextContent('Year 3 Batch 1');
    await user.click(screen.getByRole('link', { name: 'All people' }));
    expect(await screen.findByRole('list', { name: 'People' })).toBeInTheDocument();
  });

  it('opens_a_person_from_the_list', async () => {
    const { user } = renderStudio({ plugins, nav: r0AdminNav, path });

    await user.click(await screen.findByRole('link', { name: 'Aarav Sharma' }));
    expect(await screen.findByRole('heading', { name: 'Aarav Sharma', level: 1 })).toBeInTheDocument();
  });

  it('says_when_the_linked_person_is_not_on_the_list', async () => {
    renderStudio({ plugins, nav: r0AdminNav, path: `${path}?person=nobody` });

    expect(await screen.findByRole('heading', { name: 'This person is not on the list' })).toBeInTheDocument();
  });

  it('finds_people_by_name_email_or_batch', async () => {
    const { user } = renderStudio({ plugins, nav: r0AdminNav, path });

    const search = await screen.findByRole('searchbox', { name: 'Search people' });
    await user.type(search, 'year 3 batch');
    expect(screen.getAllByRole('listitem').filter((item) => item.textContent.includes('Aarav Sharma'))).toHaveLength(1);
    expect(screen.queryByRole('link', { name: 'Lakshmi Anand' })).not.toBeInTheDocument();
    await user.clear(search);
    await user.type(search, 'zzz');
    expect(screen.getByRole('heading', { name: 'Nobody matches' })).toBeInTheDocument();
  });

  it('filters_by_each_held_role_with_a_count', async () => {
    const { user } = renderStudio({ plugins, nav: r0AdminNav, path });

    const filter = await screen.findByRole('group', { name: 'People by role' });
    expect(within(filter).getAllByRole('radio').map((choice) => choice.parentElement?.textContent)).toEqual([
      'All (2)',
      'Admin (1)',
      'Student (1)',
    ]);

    await user.click(within(filter).getByRole('radio', { name: 'Admin (1)' }));
    expect(within(screen.getByRole('list', { name: 'People' })).getAllByRole('listitem')).toHaveLength(1);
    expect(screen.getByRole('link', { name: 'Lakshmi Anand' })).toBeInTheDocument();
  });

  it('shows_role_names_and_never_a_permission_key', async () => {
    server.use(...asAdmin());
    renderStudio({ plugins, nav: r0AdminNav, path });

    await screen.findByRole('list', { name: 'People' });
    expect(screen.queryByText(/\b(chat|people|labs|grading|roles)\.[a-z_]+\b/)).not.toBeInTheDocument();
  });

  it('shows_who_has_a_key_or_cluster_access_and_what_each_role_means_to_an_admin', async () => {
    server.use(...asAdmin());
    renderStudio({ plugins, nav: r0AdminNav, path });

    const list = await screen.findByRole('list', { name: 'People' });
    expect(await within(list).findByText('Has access key, cluster access')).toBeInTheDocument();
    expect(within(list).getAllByText(/^Has /)).toHaveLength(1);
    const help = (await screen.findByText('What each role means')).closest('details') ?? document.body;
    expect(help).toHaveTextContent('Books GPUs and fine-tunes models.');
    expect(help).toHaveTextContent('Reads platform insights.');
  });

  it('shows_the_role_key_and_cluster_access_of_one_person', async () => {
    server.use(...asAdmin());
    renderStudio({ plugins, nav: r0AdminNav, path: aaravPath });

    expect(await screen.findByRole('combobox', { name: 'Role of Aarav Sharma' })).toHaveDisplayValue('Student');
    expect(await screen.findByText('On. Their Rancher username is aarav.sharma.')).toBeInTheDocument();
    expect(await screen.findByText('Has a key')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Turn cluster access off for Aarav Sharma' })).toBeInTheDocument();
  });

  it('changes_a_role_with_one_call', async () => {
    const sent: unknown[] = [];
    server.use(
      ...asAdmin(),
      http.put(`*/api/clusterops/access/accounts/${aarav}/role`, async ({ request }) => {
        sent.push(await request.json());
        return HttpResponse.json({ cluster: 'updated', detail: null });
      }),
    );
    const { user } = renderStudio({ plugins, nav: r0AdminNav, path: aaravPath });

    const choice = await screen.findByRole('combobox', { name: 'Role of Aarav Sharma' });
    await user.selectOptions(choice, 'Researcher');
    const dialog = await screen.findByRole('dialog', { name: 'Make Aarav Sharma Researcher?' });
    expect(dialog).toHaveTextContent('They lose the Student role: Opens labs and chats with the student model.');
    expect(dialog).toHaveTextContent('As Researcher: Books GPUs and fine-tunes models.');
    expect(sent).toEqual([]);
    await user.click(within(dialog).getByRole('button', { name: 'Make them Researcher' }));

    expect(await screen.findByText('Aarav Sharma is now Researcher.')).toBeInTheDocument();
    expect(sent).toEqual([{ role: '0b5e2a52-6f0e-4f43-9a51-3f1f1d0c8b03' }]);
  });

  it('keeps_the_role_when_the_change_is_cancelled', async () => {
    const sent: unknown[] = [];
    server.use(
      ...asAdmin(),
      http.put(`*/api/clusterops/access/accounts/${aarav}/role`, async ({ request }) => {
        sent.push(await request.json());
        return HttpResponse.json({ cluster: 'updated', detail: null });
      }),
    );
    const { user } = renderStudio({ plugins, nav: r0AdminNav, path: aaravPath });

    const choice = await screen.findByRole('combobox', { name: 'Role of Aarav Sharma' });
    await user.selectOptions(choice, 'Management');
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Cancel' }));

    expect(screen.queryByRole('dialog')).not.toBeInTheDocument();
    expect(choice).toHaveDisplayValue('Student');
    expect(sent).toEqual([]);
  });

  it('locks_your_own_role_and_never_offers_to_disable_you', async () => {
    server.use(...asAdmin());
    renderStudio({ plugins, nav: r0AdminNav, path: lakshmiPath });

    const mine = await screen.findByRole('combobox', { name: 'Role of Lakshmi Anand' });
    expect(mine).toBeDisabled();
    expect(mine).toHaveAttribute('title', 'You cannot change your own role. Ask another administrator.');
    expect(screen.getByText('You cannot change your own role. Ask another administrator.')).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: 'Disable Lakshmi Anand' })).not.toBeInTheDocument();
  });

  it('offers_to_disable_someone_else', async () => {
    server.use(...asAdmin());
    renderStudio({ plugins, nav: r0AdminNav, path: aaravPath });

    expect(await screen.findByRole('button', { name: 'Disable Aarav Sharma' })).toBeInTheDocument();
  });

  it('offers_management_as_a_role', async () => {
    server.use(...asAdmin());
    renderStudio({ plugins, nav: r0AdminNav, path: aaravPath });

    const choice = await screen.findByRole('combobox', { name: 'Role of Aarav Sharma' });
    expect(within(choice).getByRole('option', { name: 'Management' })).toBeInTheDocument();
  });

  it('says_when_the_role_changed_but_the_cluster_roles_did_not', async () => {
    server.use(
      ...asAdmin(),
      http.put(`*/api/clusterops/access/accounts/${aarav}/role`, () =>
        HttpResponse.json({ cluster: 'failed', detail: 'The cluster did not answer.' }),
      ),
    );
    const { user } = renderStudio({ plugins, nav: r0AdminNav, path: aaravPath });

    await user.selectOptions(await screen.findByRole('combobox', { name: 'Role of Aarav Sharma' }), 'Researcher');
    await user.click(await screen.findByRole('button', { name: 'Make them Researcher' }));

    expect(await screen.findByText(/now Researcher, but their cluster roles could not be updated/)).toBeInTheDocument();
  });

  it('turns_cluster_access_on_for_one_person', async () => {
    const sent: unknown[] = [];
    server.use(
      ...asAdmin(),
      http.put(`*/api/clusterops/access/accounts/${lakshmi}`, async ({ request }) => {
        sent.push(await request.json());
        return HttpResponse.json({ outcome: 'done', detail: 'Added lab.admin.' });
      }),
    );
    const { user } = renderStudio({ plugins, nav: r0AdminNav, path: lakshmiPath });

    await user.click(await screen.findByRole('button', { name: 'Turn cluster access on for Lakshmi Anand' }));

    expect(await screen.findByText(/Cluster access is on for Lakshmi Anand/)).toBeInTheDocument();
    expect(sent).toEqual([{ on: true }]);
  });

  it('says_in_one_sentence_why_cluster_access_did_not_change', async () => {
    server.use(
      ...asAdmin(),
      http.put(`*/api/clusterops/access/accounts/${aarav}`, () =>
        HttpResponse.json(
          { code: 'high_risk_not_allowed', message: 'Turning off cluster access needs the high-risk right.' },
          { status: 403 },
        ),
      ),
    );
    const { user } = renderStudio({ plugins, nav: r0AdminNav, path: aaravPath });

    await user.click(await screen.findByRole('button', { name: 'Turn cluster access off for Aarav Sharma' }));

    expect(await screen.findByText('Turning off cluster access needs the high-risk right.')).toBeInTheDocument();
  });

  it('disables_a_person_with_one_call', async () => {
    const sent: unknown[] = [];
    server.use(
      ...asAdmin(),
      http.put(`*/api/clusterops/access/accounts/${aarav}/sign-in`, async ({ request }) => {
        sent.push(await request.json());
        return new HttpResponse(null, { status: 204 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: r0AdminNav, path: aaravPath });

    await user.click(await screen.findByRole('button', { name: 'Disable Aarav Sharma' }));
    const dialog = await screen.findByRole('dialog', { name: 'Disable Aarav Sharma?' });
    expect(dialog).toHaveTextContent(/signed out at once, their access keys stop working/);
    expect(sent).toEqual([]);
    await user.click(within(dialog).getByRole('button', { name: 'Disable' }));

    expect(await screen.findByText(/Aarav Sharma is disabled/)).toBeInTheDocument();
    expect(sent).toEqual([{ disabled: true }]);
  });

  it('disables_a_person_through_people_when_the_cluster_console_is_off', async () => {
    const sent: unknown[] = [];
    server.use(
      ...asAdmin(),
      http.put(`*/api/clusterops/access/accounts/${aarav}/sign-in`, () =>
        HttpResponse.json({ code: 'not_found', message: 'There is nothing at this address.' }, { status: 404 }),
      ),
      http.put(`*/api/people/users/${aarav}/disabled`, async ({ request }) => {
        sent.push(await request.json());
        return new HttpResponse(null, { status: 204 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: r0AdminNav, path: aaravPath });

    await user.click(await screen.findByRole('button', { name: 'Disable Aarav Sharma' }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Disable' }));

    expect(await screen.findByText(/Aarav Sharma is disabled/)).toBeInTheDocument();
    expect(sent).toEqual([{ disabled: true }]);
  });

  it('says_so_when_disabling_could_not_turn_cluster_access_off', async () => {
    server.use(
      ...asAdmin(),
      http.put(`*/api/clusterops/access/accounts/${aarav}/sign-in`, () =>
        HttpResponse.json(
          {
            code: 'cluster_access_still_on',
            message: 'Nothing was changed: their cluster account could not be turned off.',
          },
          { status: 502 },
        ),
      ),
    );
    const { user } = renderStudio({ plugins, nav: r0AdminNav, path: aaravPath });

    await user.click(await screen.findByRole('button', { name: 'Disable Aarav Sharma' }));
    await user.click(within(await screen.findByRole('dialog')).getByRole('button', { name: 'Disable' }));

    expect(await screen.findByText(/Nothing was changed/)).toBeInTheDocument();
  });

  it('offers_enable_for_a_disabled_person', async () => {
    server.use(
      ...asAdmin(),
      serveApi('/api/people/users', {
        users: [{ ...users[0], disabled_at: '2026-12-02T10:00:00Z' }, users[1]],
      }),
    );
    renderStudio({ plugins, nav: r0AdminNav, path: aaravPath });

    expect(await screen.findByRole('button', { name: 'Enable Aarav Sharma' })).toBeInTheDocument();
    expect(screen.getByText('Disabled')).toBeInTheDocument();
  });

  it('adds_a_faculty_member_before_their_first_sign_in_with_their_classes', async () => {
    const added: unknown[] = [];
    const taught: string[] = [];
    const newcomer = '0b5e2a52-6f0e-4f43-9a51-3f1f1d0c8a09';
    server.use(
      ...asAdmin(),
      http.post('*/api/people/users', async ({ request }) => {
        added.push(await request.json());
        return HttpResponse.json({ id: newcomer }, { status: 201 });
      }),
      http.put('*/api/people/cohorts/:cohort/faculty/:faculty', ({ params }) => {
        taught.push(`${String(params.cohort)} ${String(params.faculty)}`);
        return new HttpResponse(null, { status: 204 });
      }),
    );
    const { user } = renderStudio({ plugins, nav: r0AdminNav, path });

    await user.click(await screen.findByRole('button', { name: 'Add a person' }));
    const form = screen.getByRole('form', { name: 'Add a person' });
    await user.type(within(form).getByLabelText('Name'), 'Meera Iyer');
    await user.type(within(form).getByLabelText('REVA email address'), 'meera@reva.example');
    await user.selectOptions(await within(form).findByLabelText('Role'), 'Faculty');
    await user.click(await within(form).findByRole('checkbox', { name: 'Year 3 Batch 1' }));
    await user.click(within(form).getByRole('button', { name: 'Add person' }));

    expect(await screen.findByText(/Added Meera Iyer as Faculty/)).toBeInTheDocument();
    expect(added).toEqual([
      { display_name: 'Meera Iyer', email: 'meera@reva.example', role: '0b5e2a52-6f0e-4f43-9a51-3f1f1d0c8b02' },
    ]);
    expect(taught).toEqual([`${cohort} ${newcomer}`]);
  });

  it('shows_why_a_person_could_not_be_added', async () => {
    server.use(
      ...asAdmin(),
      http.post('*/api/people/users', () =>
        HttpResponse.json(
          { code: 'email_taken', message: 'Someone with meera@reva.example is already on the list of people.' },
          { status: 409 },
        ),
      ),
    );
    const { user } = renderStudio({ plugins, nav: r0AdminNav, path });

    await user.click(await screen.findByRole('button', { name: 'Add a person' }));
    const form = screen.getByRole('form', { name: 'Add a person' });
    await user.type(within(form).getByLabelText('Name'), 'Meera Iyer');
    await user.type(within(form).getByLabelText('REVA email address'), 'meera@reva.example');
    await user.click(within(form).getByRole('button', { name: 'Add person' }));

    expect(await within(form).findByText('Someone with meera@reva.example is already on the list of people.')).toBeInTheDocument();
  });

  it('shows_loading_while_the_people_are_fetched', async () => {
    server.use(holdApi('/api/people/users'));
    renderStudio({ plugins, nav: r0AdminNav, path });

    expect(await screen.findByText('Loading the people')).toBeInTheDocument();
  });

  it('says_what_to_do_when_nobody_is_on_the_list', async () => {
    server.use(serveApi('/api/people/users', { users: [] }));
    renderStudio({ plugins, nav: r0AdminNav, path });

    expect(await screen.findByRole('heading', { name: 'Nobody is on the list yet' })).toBeInTheDocument();
    expect(screen.getByText(/choose Add a person/)).toBeInTheDocument();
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
    expect(screen.queryByRole('list', { name: 'People' })).not.toBeInTheDocument();
  });

  it('shows_denied_when_the_server_refuses', async () => {
    server.use(failApi('/api/people/users', 403, 'people.list_users is required'));
    renderStudio({ plugins, nav: r0AdminNav, path });

    expect(await screen.findByRole('heading', { name: 'You do not have access to this page' })).toBeInTheDocument();
  });
});
