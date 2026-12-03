import { screen, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import type { ShellNav } from '../../api/client';
import { failApi, serveApi } from '../../mocks/handlers';
import { r0AdminNav, r0StudentNav } from '../../mocks/navigation';
import { server } from '../../mocks/server';
import { renderStudio } from '../../test/renderStudio';
import { plugins } from '..';

function groupTitles() {
  return within(screen.getByRole('main'))
    .getAllByRole('region')
    .map((region) => within(region).getByRole('heading').textContent);
}

function person(roles: string[], permissions: string[]) {
  return serveApi('/api/auth/me', {
    id: '0190c4a2-3333-7000-8000-000000000003',
    display_name: 'Test Person',
    roles,
    permissions,
    everywhere: permissions,
    labs: [],
    batches: [],
  });
}

const home = { title: null, entries: [{ plugin: 'home', path: '/', label: 'Home' }] };

const facultyAndResearcherNav: ShellNav = {
  person: { display_name: 'Priya Nair', roles: ['Faculty', 'Researcher'] },
  sections: [
    home,
    { title: 'Teaching', entries: [{ plugin: 'labs', path: '/teaching/labs', label: 'Lab builder' }] },
    { title: 'Compute', entries: [{ plugin: 'booking', path: '/research', label: 'Research home' }] },
  ],
};

describe('role homes', () => {
  it('a_student_home_offers_chat_under_learning', async () => {
    renderStudio({ plugins, nav: r0StudentNav });

    expect(await screen.findByRole('heading', { level: 1, name: 'Welcome, Aarav' })).toBeInTheDocument();
    expect(screen.getByText('Student workspace')).toBeInTheDocument();
    expect(await screen.findByRole('region', { name: 'Learning' })).toBeInTheDocument();
    expect(groupTitles()).toEqual(['Your next step', 'Learning']);
  });

  it('shows_one_next_step_card_chosen_from_the_first_group', async () => {
    server.use(person(['Admin'], ['roles.view', 'monitoring.view', 'chat.use']));
    const nav: ShellNav = {
      ...r0AdminNav,
      sections: [
        ...r0AdminNav.sections,
        { title: 'Administration', entries: [{ plugin: 'access', path: '/admin/access', label: 'Roles and access' }] },
      ],
    };
    renderStudio({ plugins, nav });

    const next = await screen.findByRole('region', { name: 'Your next step' });
    expect(within(next).getByRole('link', { name: 'Check who can do what' })).toHaveAttribute('href', '/admin/access');
    expect(screen.getAllByRole('region', { name: 'Your next step' })).toHaveLength(1);
  });

  it('a_person_with_faculty_and_researcher_roles_sees_both_card_groups', async () => {
    server.use(
      person(['Faculty', 'Researcher'], ['labs.author', 'booking.book_researcher_slice', 'shell.navigate']),
    );
    renderStudio({ plugins, nav: facultyAndResearcherNav });

    await screen.findByRole('region', { name: 'Teaching' });
    expect(groupTitles()).toEqual(['Your next step', 'Teaching', 'Research']);
    expect(screen.getByText('Faculty and Researcher workspace')).toBeInTheDocument();
    expect(screen.getByRole('link', { name: /Book a GPU for research/ })).toHaveAttribute('href', '/research');
  });

  it('builds_cards_from_permissions_and_hides_areas_the_person_does_not_hold', async () => {
    server.use(person(['Student'], ['labs.open']));
    const nav: ShellNav = {
      person: { display_name: 'Aarav Sharma', roles: ['Student'] },
      sections: [home, { title: 'Learn', entries: [{ plugin: 'labs', path: '/labs', label: 'Labs' }] }],
    };
    renderStudio({ plugins, nav });

    expect(await screen.findAllByRole('link', { name: /Open your labs/ })).toHaveLength(2);
    expect(screen.queryByRole('link', { name: /Chat with the class model/ })).not.toBeInTheDocument();
    expect(screen.queryByRole('region', { name: 'Teaching' })).not.toBeInTheDocument();
  });

  it('says_what_to_do_when_no_area_is_open_yet', async () => {
    server.use(person([], ['shell.navigate']));
    renderStudio({ plugins, nav: { person: { display_name: 'New Person', roles: [] }, sections: [home] } });

    expect(await screen.findByText('No studio areas are open to you yet')).toBeInTheDocument();
    expect(screen.getByText(/give your account a role/)).toBeInTheDocument();
  });

  it('shows_a_retry_when_the_permissions_cannot_be_read', async () => {
    server.use(failApi('/api/auth/me', 503, 'The studio could not read your account. Try again in a minute.'));
    renderStudio({ plugins, nav: r0StudentNav });

    expect(await screen.findByText('Your workspace could not be loaded')).toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Try again' })).toBeInTheDocument();
  });
});
