import { describe, expect, it } from 'vitest';
import type { ShellNav } from '../api/client';
import { buildWorkspace } from './workspace';
import type { StudioPlugin } from './plugin';

function manifest(id: string, ...paths: string[]): StudioPlugin {
  return { id, routes: [], nav: paths.map((path) => ({ path, icon: 'home' })) };
}

const nav: ShellNav = {
  person: { display_name: 'Diya Patel', roles: ['Researcher'] },
  sections: [
    { title: null, entries: [{ plugin: 'home', path: '/', label: 'Home' }] },
    {
      title: 'Compute',
      entries: [
        { plugin: 'queue', path: '/experiments', label: 'Queued jobs' },
        { plugin: 'booking', path: '/research', label: 'Book GPU' },
        { plugin: 'finetune', path: '/finetune', label: 'Fine-tuning' },
      ],
    },
    { title: 'Data', entries: [{ plugin: 'datasets', path: '/datasets', label: 'Datasets' }] },
  ],
};

describe('buildWorkspace', () => {
  it('shows_every_page_the_person_may_open_whatever_their_role_is_called', () => {
    const custom: ShellNav = {
      person: { display_name: 'Lab Coordinator', roles: ['Lab coordinator'] },
      sections: [
        { title: null, entries: [{ plugin: 'home', path: '/', label: 'Home' }] },
        {
          title: 'Teaching',
          entries: [
            { plugin: 'labs', path: '/teaching/labs', label: 'Labs' },
            { plugin: 'labs', path: '/labs', label: 'My labs' },
          ],
        },
        { title: 'Administration', entries: [{ plugin: 'admin', path: '/admin/audit', label: 'Audit log' }] },
      ],
    };
    const workspace = buildWorkspace(custom, [
      manifest('home', '/'),
      manifest('labs', '/labs', '/teaching/labs'),
      manifest('admin', '/admin/audit'),
    ]);

    expect(workspace.sections.flatMap((section) => section.links.map((link) => [link.label, link.path]))).toEqual([
      ['Home', '/'],
      ['My labs', '/labs'],
      ['Build labs', '/teaching/labs'],
      ['Audit log', '/admin/audit'],
    ]);
  });

  it('keeps_the_role_menu_order_and_labels_for_entries_the_web_app_can_open', () => {
    const workspace = buildWorkspace(nav, [
      manifest('queue', '/experiments'),
      manifest('booking', '/research'),
      manifest('home', '/'),
    ]);

    expect(workspace.sections.map((section) => [section.title, section.links.map((link) => link.label)])).toEqual([
      [null, ['Home', 'Book a GPU', 'Training jobs']],
    ]);
  });

  it('drops_a_section_whose_entries_have_no_page_in_this_build', () => {
    const workspace = buildWorkspace(nav, [manifest('home', '/')]);

    expect(workspace.sections.map((section) => section.title)).toEqual([null]);
  });

  it('matches_entries_by_plugin_and_path_together', () => {
    const workspace = buildWorkspace(nav, [manifest('finetune', '/research')]);

    expect(workspace.sections).toEqual([]);
  });

  it('permits_only_plugins_with_a_shown_link', () => {
    const workspace = buildWorkspace(nav, [manifest('home', '/'), manifest('booking', '/research'), manifest('datasets')]);

    expect([...workspace.plugins].sort()).toEqual(['booking', 'home']);
  });

  it('gathers_panels_that_plugins_add_to_other_pages', () => {
    function DatasetsExtra() {
      return null;
    }
    function NotebookExtra() {
      return null;
    }
    const workspace = buildWorkspace(nav, [
      manifest('home', '/'),
      { ...manifest('kaggle'), panels: { datasets: DatasetsExtra, notebook: NotebookExtra } },
    ]);

    expect(workspace.panels.datasets).toEqual([DatasetsExtra]);
    expect(workspace.panels.notebook).toEqual([NotebookExtra]);
  });
});
