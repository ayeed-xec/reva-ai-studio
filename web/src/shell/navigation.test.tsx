import { cleanup, screen, waitFor, within } from '@testing-library/react';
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
      [
        null,
        [
          'Overview',
          'Approvals',
          'People and batches',
          'AI models',
          'Reports',
          'Settings',
          'Audit log',
          'Research',
        ],
      ],
      ['Teaching', ['Grading']],
      ['Personal', ['AI chat', 'My account']],
      ['Advanced', ['Cluster console', 'Role permissions', 'Connections', 'Features']],
    ]);
  });

  it('shows_a_faculty_member_only_teaching', async () => {
    expect(await menuOf(facultyNav)).toEqual([
      [null, ['Home', 'My batches', 'Build labs', 'Grading']],
      ['Personal', ['My account']],
    ]);
  });

  it('shows_a_student_only_learning', async () => {
    expect(await menuOf(learnerNav)).toEqual([[null, ['Home', 'My labs', 'My grades', 'My account']]]);
  });

  it('shows_a_researcher_only_research', async () => {
    expect(await menuOf(researcherNav)).toEqual([[null, ['Home', 'Book a GPU', 'Training jobs', 'Fine-tune', 'My account']]]);
  });

  it('merges_usage_and_insights_into_reports_and_budgets_and_limits_into_settings', async () => {
    const nav: ShellNav = {
      person: { display_name: 'Lakshmi Anand', roles: ['Admin', 'Management'] },
      sections: [
        { title: null, entries: [{ plugin: 'home', path: '/', label: 'Home' }] },
        { title: 'AI', entries: [{ plugin: 'gateway', path: '/usage', label: 'My usage' }] },
        {
          title: 'Administration',
          entries: [
            { plugin: 'gateway', path: '/admin/usage', label: 'Token usage' },
            { plugin: 'gateway', path: '/admin/budgets', label: 'Token budgets' },
            { plugin: 'admin', path: '/admin/settings', label: 'Settings' },
          ],
        },
        { title: 'Insights', entries: [{ plugin: 'insights', path: '/insights', label: 'Insights' }] },
      ],
    };

    expect(await menuOf(nav)).toEqual([
      [null, ['Overview', 'AI models', 'Reports', 'Settings']],
      ['Personal', ['My account']],
    ]);
  });

  it('lists_fine_tuning_for_anyone_who_may_open_it_and_never_the_removed_gpu_time_page', async () => {
    const entries = [
      { plugin: 'finetune', path: '/finetune', label: 'Fine-tune' },
      { plugin: 'people', path: '/gpu-hours', label: 'Request GPU hours' },
    ];
    const home = { title: null, entries: [{ plugin: 'home', path: '/', label: 'Home' }] };
    const student: ShellNav = {
      person: { display_name: 'Aarav Sharma', roles: ['Student'] },
      sections: [home, { title: 'Compute', entries }],
    };
    renderStudio({ plugins, nav: student });
    await screen.findByRole('heading', { level: 1, name: /Welcome/ });
    expect(menu()).toEqual([[null, ['Home', 'Fine-tune a model', 'My account']]]);
    cleanup();

    const researcher: ShellNav = { ...student, person: { display_name: 'Diya Patel', roles: ['Researcher'] } };
    expect(await menuOf(researcher)).toEqual([[null, ['Home', 'Fine-tune', 'My account']]]);
  });

  it('leaves_an_unknown_section_out_of_the_menu', async () => {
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

    expect(menu()).toEqual([[null, ['Home', 'My labs', 'My grades', 'My account']]]);
  });
});

describe('page trail', () => {
  it('shows_where_you_are_and_names_the_browser_tab_after_the_page', async () => {
    renderStudio({ plugins: pagesFor(liveAdminNav), nav: liveAdminNav, path: '/admin/users' });

    await screen.findByRole('heading', { level: 1, name: 'People page' });
    const trail = screen.getByRole('navigation', { name: 'Breadcrumb' });
    expect(within(trail).getAllByRole('listitem').map((item) => item.textContent.replace('/', ''))).toEqual([
      'Home',
      'People and batches',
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
    const tabs = screen.getByRole('navigation', { name: 'Settings pages' });
    expect(within(tabs).getAllByRole('link').map((link) => link.textContent)).toEqual([
      'General',
      'Class model limits',
      'Notification messages',
      'Sent notifications',
      'Sign-in',
    ]);

    await user.click(within(tabs).getByRole('link', { name: 'Sent notifications' }));

    await screen.findByRole('heading', { level: 1, name: 'Notification log page' });
    const after = screen.getByRole('navigation', { name: 'Settings pages' });
    expect(within(after).getByRole('link', { name: 'Sent notifications' })).toHaveAttribute('aria-current', 'page');
    const nav = screen.getByRole('navigation', { name: 'Studio' });
    expect(within(nav).getByRole('link', { name: 'Settings' })).toHaveAttribute('aria-current', 'page');
  });

  it('keeps_every_old_address_working', async () => {
    renderStudio({ plugins: pagesFor(liveAdminNav), nav: liveAdminNav, path: '/admin/training-queue' });

    expect(await screen.findByRole('heading', { level: 1, name: 'Waiting training jobs page' })).toBeInTheDocument();
    const tabs = screen.getByRole('navigation', { name: 'Research pages' });
    expect(within(tabs).getByRole('link', { name: 'Training queue' })).toHaveAttribute('aria-current', 'page');
  });

  it('links_back_to_the_list_from_a_detail_page', async () => {
    const batch = fixturePlugin('people', '/admin/batches/:cohortId', 'One batch');
    renderStudio({ plugins: [...pagesFor(liveAdminNav), batch.plugin], nav: liveAdminNav, path: '/admin/batches/b1' });

    await screen.findByRole('heading', { level: 1, name: 'One batch' });
    const trail = screen.getByRole('navigation', { name: 'Breadcrumb' });
    expect(within(trail).getByRole('link', { name: 'Batches' })).toHaveAttribute('href', '/admin/batches');
  });

  it('does_not_repeat_a_family_name_that_is_also_the_page_name', async () => {
    const nav: ShellNav = {
      person: { display_name: 'Priya Nair', roles: ['Faculty'] },
      sections: [
        { title: null, entries: [{ plugin: 'home', path: '/', label: 'Home' }] },
        {
          title: 'Teaching',
          entries: [
            { plugin: 'people', path: '/batches', label: 'My batches' },
            { plugin: 'notebooks', path: '/notebooks/students', label: 'Student notebooks' },
          ],
        },
      ],
    };
    renderStudio({ plugins: pagesFor(nav), nav, path: '/batches' });

    await screen.findByRole('heading', { level: 1, name: 'My batches page' });
    const trail = screen.getByRole('navigation', { name: 'Breadcrumb' });
    expect(within(trail).getAllByRole('listitem').map((item) => item.textContent.replace('/', ''))).toEqual([
      'Home',
      'My batches',
    ]);
    const tabs = screen.getByRole('navigation', { name: 'My batches pages' });
    expect(within(tabs).getAllByRole('link').map((link) => link.textContent)).toEqual(['My batches', 'Student notebooks']);
  });

  it('shows_no_trail_on_home', async () => {
    renderStudio({ plugins: [homePlugin], nav: learnerNav });

    await screen.findByRole('heading', { level: 1, name: 'Welcome, Aarav' });
    expect(screen.queryByRole('navigation', { name: 'Breadcrumb' })).not.toBeInTheDocument();
  });
});
