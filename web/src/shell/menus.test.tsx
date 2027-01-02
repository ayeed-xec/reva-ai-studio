import { screen, within } from '@testing-library/react';
import { describe, expect, it } from 'vitest';
import type { ShellNav } from '../api/client';
import { plugins } from '../plugins';
import { renderStudio } from '../test/renderStudio';
import { removedPaths } from './navMap';
import { buildWorkspace } from './workspace';

const everyEntry = [
  ['labs', '/labs'],
  ['grading', '/grading'],
  ['notebooks', '/notebooks'],
  ['datasets', '/datasets'],
  ['people', '/batches'],
  ['labs', '/teaching/library'],
  ['labs', '/teaching/labs'],
  ['grading', '/grading/review'],
  ['notebooks', '/notebooks/students'],
  ['gateway', '/teaching/usage'],
  ['people', '/endorse-hours'],
  ['labs', '/admin/library'],
  ['booking', '/research'],
  ['queue', '/experiments'],
  ['finetune', '/finetune'],
  ['people', '/gpu-hours'],
  ['models', '/my-models'],
  ['chat', '/chat'],
  ['chat', '/models'],
  ['gateway', '/access-keys'],
  ['gateway', '/usage'],
  ['people', '/admin/requests'],
  ['people', '/admin/users'],
  ['people', '/admin/batches'],
  ['access', '/admin/access'],
  ['monitoring', '/admin/monitoring'],
  ['booking', '/admin/allocation'],
  ['queue', '/admin/training-queue'],
  ['admin', '/admin/models'],
  ['gateway', '/admin/gateway'],
  ['gateway', '/admin/usage'],
  ['gateway', '/admin/budgets'],
  ['gateway', '/admin/access-keys'],
  ['gateway', '/admin/settings/access-keys'],
  ['clusterops', '/clusterops'],
  ['insights', '/insights'],
  ['admin', '/admin/settings'],
  ['planner', '/admin/settings/gpu'],
  ['settings', '/admin/settings/features'],
  ['settings', '/admin/settings/sign-in'],
  ['settings', '/admin/settings/connections'],
  ['notifications', '/admin/notifications/templates'],
  ['notifications', '/admin/notifications/deliveries'],
  ['datasets', '/admin/datasets'],
  ['extensions', '/admin/addons'],
  ['admin', '/admin/audit'],
  ['notifications', '/settings/notifications'],
  ['extensions', '/addons'],
  ['releases', '/releases'],
] as const;

function everything(roles: string[], off: string[] = ['researcher']): ShellNav {
  return {
    person: { display_name: 'Fixture Person', roles },
    sections: [
      { title: null, entries: [{ plugin: 'home', path: '/', label: 'Home' }] },
      { title: 'All', entries: everyEntry.map(([plugin, path]) => ({ plugin, path, label: path })) },
    ],
    off,
  };
}

function pathsOf(nav: ShellNav) {
  return buildWorkspace(nav, plugins).sections.flatMap((section) =>
    section.links.flatMap((link) => link.pages.map((page) => page.path)),
  );
}

function menuOf(nav: ShellNav) {
  return buildWorkspace(nav, plugins).sections.map((section) => [section.title, section.links.map((link) => link.label)]);
}

describe('role menus', () => {
  it('puts_a_students_learning_pages_first', () => {
    const pages = menuOf(everything(['Student']))[0]?.[1];
    expect(pages?.slice(0, 5)).toEqual(['Home', 'My labs', 'My notebooks', 'My grades', 'AI chat']);
    expect(pages?.at(-1)).toBe('My account');
  });

  it('puts_a_mentors_teaching_pages_first', () => {
    const [teaching, personal] = menuOf(everything(['Faculty']));
    expect(teaching).toEqual([null, ['Home', 'My batches', 'Build labs', 'Grading', 'Reports']]);
    expect(personal?.[0]).toBe('Personal');
    expect(personal?.[1]?.at(-1)).toBe('My account');
  });

  it('puts_an_admins_running_pages_first_with_teaching_personal_and_advanced_apart', () => {
    const [main, teaching, personal, advanced] = menuOf(everything(['Admin']));
    expect(main?.[1]?.slice(0, 7)).toEqual([
      'Overview',
      'Approvals',
      'People and batches',
      'AI models',
      'Reports',
      'Settings',
      'Audit log',
    ]);
    expect(teaching?.[0]).toBe('Teaching');
    expect(teaching?.[1]).toContain('Grading');
    expect(personal?.[0]).toBe('Personal');
    expect(personal?.[1]).toContain('My account');
    expect(advanced).toEqual(['Advanced', ['Cluster console', 'Role permissions', 'Connections', 'Features']]);
  });

  it('joins_merged_pages_as_tabs', () => {
    const links = buildWorkspace(everything(['Admin']), plugins).sections.flatMap((section) => section.links);
    const tabs = (label: string) => links.find((link) => link.label === label)?.pages.map((page) => page.label);
    expect(tabs('Reports')).toEqual(['Token usage', 'Batch usage', 'Insights', 'GPU overview']);
    expect(tabs('Settings')).toEqual([
      'General',
      'GPU and planning',
      'Token budgets',
      'Class model limits',
      'Access key rules',
      'Notification messages',
      'Sent notifications',
      'Sign-in',
      'Dataset storage',
      'Manage lab library',
    ]);
    const mentor = buildWorkspace(everything(['Faculty']), plugins).sections.flatMap((section) => section.links);
    expect(mentor.find((link) => link.label === 'My batches')?.pages.map((page) => page.label)).toEqual([
      'My batches',
      'Student notebooks',
    ]);
  });

  it('keeps_access_keys_under_my_account_for_students_mentors_and_people_with_inference_only', () => {
    const tabs = (roles: string[], label: string) =>
      buildWorkspace(everything(roles), plugins)
        .sections.flatMap((section) => section.links)
        .find((link) => link.label === label)
        ?.pages.map((page) => page.label);
    for (const roles of [['Student'], ['Faculty'], ['Management'], ['Inference only']]) {
      expect(tabs(roles, 'My account')).toEqual(['My account', 'My notifications', 'Access keys']);
    }
    expect(tabs(['Student'], 'AI models')).toEqual(expect.arrayContaining(['Available models', 'My usage']));
    expect(tabs(['Student'], 'AI models')).not.toContain('Access keys');
  });

  it('keeps_an_admins_and_a_researchers_access_keys_with_the_ai_models', () => {
    const links = (roles: string[]) =>
      buildWorkspace(everything(roles), plugins).sections.flatMap((section) => section.links);
    const tabs = (roles: string[], label: string) =>
      links(roles)
        .find((link) => link.label === label)
        ?.pages.map((page) => page.label);
    expect(tabs(['Admin'], 'AI models')).toEqual([
      'Models people can use',
      'Available models',
      'Access keys',
      "Everyone's access keys",
      'My usage',
      'Datasets',
      'Fine-tune a model',
    ]);
    expect(tabs(['Researcher'], 'AI models')).toEqual(['Available models', 'Access keys', 'My usage']);
    expect(tabs(['Researcher'], 'My account')).toEqual(['My account', 'My notifications']);
  });

  it('adds_no_menu_entry_for_access_keys', () => {
    const labels = (roles: string[]) =>
      buildWorkspace(everything(roles), plugins).sections.flatMap((section) => section.links.map((link) => link.label));
    for (const roles of [['Student'], ['Faculty'], ['Admin'], ['Researcher'], ['Inference only']]) {
      expect(labels(roles).filter((label) => /access key/i.test(label))).toEqual([]);
    }
  });

  it('lists_every_page_a_person_may_open_whatever_their_role', () => {
    const admin = pathsOf(everything(['Admin'])).sort();
    for (const roles of [['Student'], ['Faculty'], ['Lab coordinator']]) {
      expect(pathsOf(everything(roles)).sort()).toEqual(admin);
    }
    expect(admin).toEqual(expect.arrayContaining(['/labs', '/teaching/labs', '/admin/library', '/access-keys']));
  });

  it('lists_each_page_once', () => {
    const paths = pathsOf(everything(['Admin']));
    expect(paths).toHaveLength(new Set(paths).size);
  });

  it('never_lists_a_removed_page', () => {
    for (const roles of [['Student'], ['Faculty'], ['Admin'], ['Researcher']]) {
      const paths = buildWorkspace(everything(roles, []), plugins).sections.flatMap((section) =>
        section.links.flatMap((link) => link.pages.map((page) => page.path)),
      );
      expect(paths.filter((path) => removedPaths.includes(path))).toEqual([]);
    }
  });
});

describe('researcher phase', () => {
  it('hides_research_pages_kaggle_and_onedrive_until_it_is_turned_on', () => {
    const off = buildWorkspace(everything(['Researcher']), plugins);
    expect(off.sections.flatMap((section) => section.links.map((link) => link.label)).slice(0, 6)).toEqual([
      'Home',
      'Fine-tune',
      'My notebooks',
      'Datasets',
      'AI chat',
      'AI models',
    ]);
    expect(off.panels.datasets).toEqual([]);
    expect(off.panels.notebook).toEqual([]);
    expect([...off.off]).toEqual(expect.arrayContaining(['researcher', 'booking', 'queue', 'models', 'kaggle']));

    const on = buildWorkspace(everything(['Researcher'], []), plugins);
    expect(on.sections.flatMap((section) => section.links.map((link) => link.label)).slice(0, 9)).toEqual([
      'Home',
      'Book a GPU',
      'Training jobs',
      'My models',
      'Fine-tune',
      'My notebooks',
      'Datasets',
      'AI chat',
      'AI models',
    ]);
    expect(on.panels.datasets.length).toBeGreaterThan(0);
  });

  it('shows_the_admin_research_pages_only_in_the_researcher_phase', () => {
    const labels = (nav: ShellNav) =>
      buildWorkspace(nav, plugins).sections.flatMap((section) => section.links.map((link) => link.label));
    expect(labels(everything(['Admin']))).not.toContain('Research');
    expect(labels(everything(['Admin'], []))).toContain('Research');
  });

  it('turns_a_research_page_away_while_the_phase_is_off', async () => {
    renderStudio({ plugins, nav: everything(['Researcher']), path: '/research' });

    expect(await screen.findByRole('heading', { name: 'This feature is turned off' })).toBeInTheDocument();
  });
});

describe('removed pages', () => {
  it.each(removedPaths)('cannot_be_opened_at_%s', async (path) => {
    renderStudio({ plugins, nav: everything(['Admin', 'Faculty', 'Student'], []), path });

    expect(await screen.findByRole('heading', { name: 'There is no page at this address' })).toBeInTheDocument();
    const menu = screen.getByRole('navigation', { name: 'Studio' });
    expect(within(menu).queryByRole('link', { name: /add-ons|what's new|gpu hours|gpu time/i })).toBeNull();
  });
});
