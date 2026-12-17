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

function menuOf(nav: ShellNav) {
  return buildWorkspace(nav, plugins).sections.map((section) => [section.title, section.links.map((link) => link.label)]);
}

describe('role menus', () => {
  it('gives_a_student_their_learning_menu', () => {
    expect(menuOf(everything(['Student']))).toEqual([
      [null, ['Home', 'My labs', 'My notebooks', 'My grades', 'AI chat', 'My account']],
    ]);
  });

  it('gives_a_mentor_their_teaching_menu', () => {
    expect(menuOf(everything(['Faculty']))).toEqual([
      [null, ['Home', 'My batches', 'My labs', 'Grading', 'Reports', 'My account']],
    ]);
  });

  it('gives_an_admin_the_running_menu_with_advanced_tools_apart', () => {
    expect(menuOf(everything(['Admin']))).toEqual([
      [null, ['Overview', 'Approvals', 'People and batches', 'AI models', 'Reports', 'Settings', 'Audit log']],
      ['Advanced', ['Cluster console', 'Role permissions', 'Connections', 'Features']],
    ]);
  });

  it('joins_merged_pages_as_tabs', () => {
    const links = buildWorkspace(everything(['Admin']), plugins).sections.flatMap((section) => section.links);
    const tabs = (label: string) => links.find((link) => link.label === label)?.pages.map((page) => page.label);
    expect(tabs('Reports')).toEqual(['Token usage', 'Batch usage', 'Insights', 'GPU overview']);
    expect(tabs('Settings')).toEqual([
      'Limits',
      'GPU and planning',
      'Token budgets',
      'Class model limits',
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

  it('keeps_keys_models_usage_datasets_and_fine_tuning_away_from_students_and_mentors', () => {
    const hidden = ['/access-keys', '/models', '/usage', '/datasets', '/finetune'];
    for (const roles of [['Student'], ['Faculty']]) {
      const paths = buildWorkspace(everything(roles), plugins).sections.flatMap((section) =>
        section.links.flatMap((link) => link.pages.map((page) => page.path)),
      );
      expect(paths.filter((path) => hidden.includes(path))).toEqual([]);
    }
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
    expect(off.sections.flatMap((section) => section.links.map((link) => link.label))).toEqual([
      'Home',
      'Fine-tune',
      'My notebooks',
      'Datasets',
      'AI chat',
      'AI models',
      'My account',
    ]);
    expect(off.panels.datasets).toEqual([]);
    expect(off.panels.notebook).toEqual([]);
    expect([...off.off]).toEqual(expect.arrayContaining(['researcher', 'booking', 'queue', 'models', 'kaggle']));

    const on = buildWorkspace(everything(['Researcher'], []), plugins);
    expect(on.sections.flatMap((section) => section.links.map((link) => link.label))).toEqual([
      'Home',
      'Book a GPU',
      'Training jobs',
      'My models',
      'Fine-tune',
      'My notebooks',
      'Datasets',
      'AI chat',
      'AI models',
      'My account',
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
