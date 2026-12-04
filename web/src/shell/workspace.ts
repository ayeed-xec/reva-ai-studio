import { createContext, useContext, type ComponentType } from 'react';
import type { Person, ShellNav } from '../api/client';
import type { IconName } from '../ui/Icon';
import type { NotebookPanelProps, StudioPlugin } from './plugin';

export interface WorkspaceLink {
  plugin: string;
  path: string;
  label: string;
  icon: IconName;
}

export interface WorkspaceSection {
  title: string | null;
  links: readonly WorkspaceLink[];
}

export interface Workspace {
  person: Person;
  sections: readonly WorkspaceSection[];
  plugins: ReadonlySet<string>;
  panels: WorkspacePanels;
}

export interface WorkspacePanels {
  datasets: readonly ComponentType[];
  notebook: readonly ComponentType<NotebookPanelProps>[];
}

function linkKey(plugin: string, path: string) {
  return `${plugin} ${path}`;
}

export function buildWorkspace(nav: ShellNav, plugins: readonly StudioPlugin[]): Workspace {
  const icons = new Map(plugins.flatMap((plugin) => plugin.nav.map((item) => [linkKey(plugin.id, item.path), item.icon])));
  const sections = nav.sections
    .map((section) => ({
      title: section.title,
      links: section.entries.flatMap((entry) => {
        const icon = icons.get(linkKey(entry.plugin, entry.path));
        return icon === undefined ? [] : [{ plugin: entry.plugin, path: entry.path, label: entry.label, icon }];
      }),
    }))
    .filter((section) => section.links.length > 0);
  return {
    person: nav.person,
    sections,
    plugins: new Set(sections.flatMap((section) => section.links.map((link) => link.plugin))),
    panels: {
      datasets: plugins.flatMap((plugin) => (plugin.panels?.datasets === undefined ? [] : [plugin.panels.datasets])),
      notebook: plugins.flatMap((plugin) => (plugin.panels?.notebook === undefined ? [] : [plugin.panels.notebook])),
    },
  };
}

export const WorkspaceContext = createContext<Workspace | null>(null);

export function useWorkspace(): Workspace {
  const workspace = useContext(WorkspaceContext);
  if (workspace === null) {
    throw new Error('useWorkspace was called outside the studio shell');
  }
  return workspace;
}
