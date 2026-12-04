import { screen, waitFor, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import type { ShellNav } from '../api/client';
import { facultyNav, learnerNav, liveAdminNav, researcherNav } from '../mocks/navigation';
import { plugins } from '../plugins';
import { homePlugin } from '../plugins/home';
import { fixturePlugin } from '../test/fixturePlugins';
import { renderStudio } from '../test/renderStudio';
import type { StudioPlugin } from './plugin';

function menu() {
  const nav = screen.getByRole('navigation', { name: 'Studio' });
  return within(nav)
    .getAllByRole('list')
    .map((list) => {
      const titleId = list.getAttribute('aria-labelledby');
      const title = titleId === null ? null : (document.getElementById(titleId)?.textContent ?? null);
      return [title, within(list).getAllByRole('link').map((link) => link.textContent)];
    });
}

async function menuOf(nav: ShellNav) {
  renderStudio({ plugins, nav });
  await screen.findByRole('heading', { level: 1, name: /Welcome/ });
  return menu();
}

function pagesFor(nav: ShellNav): StudioPlugin[] {
  return [
    homePlugin,
    ...nav.sections.flatMap((section) =>
      section.entries
        .filter((entry) => entry.path !== '/')
        .map((entry) => fixturePlugin(entry.plugin, entry.path, `${entry.label} page`).plugin),
    ),
  ];
}

describe('navigation map', () => {
  it('groups_the_admin_menu_around_what_admins_want_to_do', async () => {
    expect(await menuOf(liveAdminNav)).toEqual([
      [null, ['Home']],
      ['Teaching', ['Grade work']],
      ['AI tools', ['Chat', 'Available models']],
      ['People and classes', ['Requests to approve', 'People', 'Batches', 'Roles and permissions']],
      ['GPUs and models', ['GPU overview', 'Bookings and queue', 'Manage models', 'Cluster console (advanced)']],
      ['Settings', ['Studio settings', 'Notifications', 'Audit log']],
      ['Account and help', ['My notifications', "What's built"]],
    ]);
  });

  it('shows_a_faculty_member_only_teaching', async () => {
    expect(await menuOf(facultyNav)).toEqual([
      [null, ['Home']],
      ['Teaching', ['My batches', 'Lab library', 'Build and publish labs', 'Grade work']],
      ['Account and help', ["What's built"]],
    ]);
  });

  it('shows_a_student_only_learning', async () => {
    expect(await menuOf(learnerNav)).toEqual([
      [null, ['Home']],
      ['Learn', ['My labs', 'My grades']],
      ['Research', ['Ask for GPU time']],
      ['Account and help', ["What's built"]],
    ]);
  });

  it('shows_a_researcher_only_research', async () => {
    expect(await menuOf(researcherNav)).toEqual([
      [null, ['Home']],
      ['Research', ['Book a GPU', 'Training jobs', 'Fine-tune a model']],
    ]);
  });

  it('keeps_an_unknown_section_with_its_server_name_before_account_and_help', async () => {
    const addon = fixturePlugin('extensions', '/addons/timetable', 'Timetable');
    const nav: ShellNav = {
      ...learnerNav,
      sections: [
        ...learnerNav.sections,
        { title: 'Campus', entries: [{ plugin: 'extensions', path: '/addons/timetable', label: 'Timetable' }] },
      ],
    };
    renderStudio({ plugins: [...plugins, addon.plugin], nav });
    await screen.findByRole('heading', { level: 1, name: /Welcome/ });

    expect(menu().map(([title]) => title)).toEqual([null, 'Learn', 'Research', 'Campus', 'Account and help']);
  });
});

describe('page trail', () => {
  it('shows_where_you_are_and_names_the_browser_tab_after_the_page', async () => {
    renderStudio({ plugins: pagesFor(liveAdminNav), nav: liveAdminNav, path: '/admin/users' });

    await screen.findByRole('heading', { level: 1, name: 'People page' });
    const trail = screen.getByRole('navigation', { name: 'Breadcrumb' });
    expect(within(trail).getAllByRole('listitem').map((item) => item.textContent.replace('/', ''))).toEqual([
      'Home',
      'People and classes',
      'People',
    ]);
    expect(within(trail).getByText('People')).toHaveAttribute('aria-current', 'page');
    await waitFor(() => {
      expect(document.title).toBe('People · REVA AI Studio');
    });
  });

  it('joins_merged_pages_with_tabs_and_keeps_the_menu_link_current_on_each', async () => {
    const { user } = renderStudio({ plugins: pagesFor(liveAdminNav), nav: liveAdminNav, path: '/admin/settings' });

    await screen.findByRole('heading', { level: 1, name: 'Settings page' });
    const tabs = screen.getByRole('navigation', { name: 'Studio settings pages' });
    expect(within(tabs).getAllByRole('link').map((link) => link.textContent)).toEqual([
      'Limits',
      'Features',
      'Sign-in',
      'Connections',
    ]);

    await user.click(within(tabs).getByRole('link', { name: 'Connections' }));

    await screen.findByRole('heading', { level: 1, name: 'Connections page' });
    const after = screen.getByRole('navigation', { name: 'Studio settings pages' });
    expect(within(after).getByRole('link', { name: 'Connections' })).toHaveAttribute('aria-current', 'page');
    const nav = screen.getByRole('navigation', { name: 'Studio' });
    expect(within(nav).getByRole('link', { name: 'Studio settings' })).toHaveAttribute('aria-current', 'page');
  });

  it('keeps_every_old_address_working', async () => {
    renderStudio({ plugins: pagesFor(liveAdminNav), nav: liveAdminNav, path: '/admin/training-queue' });

    expect(await screen.findByRole('heading', { level: 1, name: 'Waiting training jobs page' })).toBeInTheDocument();
    const tabs = screen.getByRole('navigation', { name: 'Bookings and queue pages' });
    expect(within(tabs).getByRole('link', { name: 'Training queue' })).toHaveAttribute('aria-current', 'page');
  });

  it('links_back_to_the_list_from_a_detail_page', async () => {
    const batch = fixturePlugin('people', '/admin/batches/:cohortId', 'One batch');
    renderStudio({ plugins: [...pagesFor(liveAdminNav), batch.plugin], nav: liveAdminNav, path: '/admin/batches/b1' });

    await screen.findByRole('heading', { level: 1, name: 'One batch' });
    const trail = screen.getByRole('navigation', { name: 'Breadcrumb' });
    expect(within(trail).getByRole('link', { name: 'Batches' })).toHaveAttribute('href', '/admin/batches');
  });

  it('shows_no_trail_on_home', async () => {
    renderStudio({ plugins: [homePlugin], nav: learnerNav });

    await screen.findByRole('heading', { level: 1, name: 'Welcome, Aarav' });
    expect(screen.queryByRole('navigation', { name: 'Breadcrumb' })).not.toBeInTheDocument();
  });
});
