import { createContext, useContext, type ComponentType } from 'react';
import type { Person, ShellNav } from '../api/client';
import type { IconName } from '../ui/Icon';
import {
  accountPath,
  menuGroups,
  menuRoleOf,
  menus,
  personalGroup,
  removedPaths,
  researcherPhasePlugins,
  teachingGroup,
  type MenuItem,
} from './navMap';

export const researcherPhase = 'researcher';
import type { FindSource, NotebookPanelProps, StudioPlugin } from './plugin';

export interface WorkspacePage {
  path: string;
  label: string;
  tab: string | null;
  words?: string | undefined;
}

export interface WorkspaceLink {
  plugin: string;
  path: string;
  label: string;
  icon: IconName;
  pages: readonly WorkspacePage[];
  tabsLabel: string | null;
}

export interface WorkspaceSection {
  title: string | null;
  links: readonly WorkspaceLink[];
}

export interface Workspace {
  person: Person;
  sections: readonly WorkspaceSection[];
  paths: ReadonlySet<string>;
  plugins: ReadonlySet<string>;
  off: ReadonlySet<string>;
  panels: WorkspacePanels;
  find: readonly FindSource[];
}

export interface WorkspacePanels {
  datasets: readonly ComponentType[];
  notebook: readonly ComponentType<NotebookPanelProps>[];
}

export interface WhereYouAre {
  section: WorkspaceSection;
  link: WorkspaceLink;
  page: WorkspacePage;
  exact: boolean;
}

interface Entry {
  plugin: string;
  path: string;
  icon: IconName;
}

function linkKey(plugin: string, path: string) {
  return `${plugin} ${path}`;
}

const accountEntry = { plugin: 'account', path: accountPath, icon: 'person' } as const;

function linkOf(item: MenuItem, entries: ReadonlyMap<string, Entry>): WorkspaceLink | null {
  const present = item.pages.flatMap((page) => {
    const entry = entries.get(page.path);
    return entry === undefined ? [] : [{ page, entry }];
  });
  const [first] = present;
  if (first === undefined) {
    return null;
  }
  const tabbed = present.length > 1;
  return {
    plugin: first.entry.plugin,
    path: first.page.path,
    label: item.label,
    icon: first.entry.icon,
    pages: present.map(({ page }) => ({ path: page.path, label: page.label, tab: tabbed ? page.label : null, words: page.words })),
    tabsLabel: tabbed ? `${item.label} pages` : null,
  };
}

function menuFor(roles: readonly string[], open: ReadonlyMap<string, Entry>): readonly MenuItem[] {
  const role = menuRoleOf(roles);
  const own = menus[role];
  const groupOf = (item: MenuItem) => (menus.mentor.includes(item) && !menus.student.includes(item) ? teachingGroup : personalGroup);
  const placed = new Set(own.flatMap((item) => item.pages.map((page) => page.path)));
  const labels = new Set(own.map((item) => item.label));
  const others: MenuItem[] = [];
  for (const item of Object.values(menus).flat()) {
    const pages = item.pages.filter((page) => open.has(page.path) && !placed.has(page.path));
    const [first] = pages;
    if (first === undefined) {
      continue;
    }
    for (const page of pages) {
      placed.add(page.path);
    }
    const label = pages.length === 1 || labels.has(item.label) ? first.label : item.label;
    labels.add(label);
    others.push({ ...item, label, pages, ...(role === 'admin' ? { group: groupOf(item) } : {}) });
  }
  const last = own.filter((item) => item.pages.some((page) => page.path === accountPath));
  const before = own.filter((item) => !last.includes(item));
  if (role !== 'mentor') {
    return [...before, ...others, ...last];
  }
  return [...before, ...[...others, ...last].map((item) => ({ ...item, group: personalGroup }) as const)];
}

export function buildWorkspace(nav: ShellNav, plugins: readonly StudioPlugin[]): Workspace {
  const icons = new Map(plugins.flatMap((plugin) => plugin.nav.map((item) => [linkKey(plugin.id, item.path), item.icon])));
  const off = new Set(nav.off ?? []);
  const researcherOff = off.has(researcherPhase);
  const served: Entry[] = nav.sections.flatMap((section) =>
    section.entries.flatMap((entry) => {
      const icon = icons.get(linkKey(entry.plugin, entry.path));
      if (icon === undefined) {
        return [];
      }
      if (researcherOff && researcherPhasePlugins.includes(entry.plugin)) {
        return [];
      }
      return [{ plugin: entry.plugin, path: entry.path, icon }];
    }),
  );
  const hasHome = served.some((entry) => entry.plugin === 'home');
  const entries = hasHome && plugins.some((plugin) => plugin.id === accountEntry.plugin) ? [...served, accountEntry] : served;
  const byPath = new Map(entries.map((entry) => [entry.path, entry]));
  const menu = menuFor(nav.person.roles, byPath);
  const sections = menuGroups
    .map((title) => ({
      title,
      links: menu
        .filter((item) => (item.group ?? null) === title)
        .flatMap((item) => {
          const link = linkOf(item, byPath);
          return link === null ? [] : [link];
        }),
    }))
    .filter((section) => section.links.length > 0);
  if (researcherOff) {
    for (const id of researcherPhasePlugins) {
      off.add(id);
    }
  }
  const paths = new Set(entries.map((entry) => entry.path).filter((path) => !removedPaths.includes(path)));
  return {
    person: nav.person,
    sections,
    paths,
    find: plugins.flatMap((plugin) => (plugin.find ?? []).filter((source) => paths.has(source.path))),
    plugins: new Set(entries.map((entry) => entry.plugin)),
    off,
    panels: {
      datasets: plugins.flatMap((plugin) =>
        plugin.panels?.datasets === undefined || (researcherOff && researcherPhasePlugins.includes(plugin.id))
          ? []
          : [plugin.panels.datasets],
      ),
      notebook: plugins.flatMap((plugin) =>
        plugin.panels?.notebook === undefined || (researcherOff && researcherPhasePlugins.includes(plugin.id))
          ? []
          : [plugin.panels.notebook],
      ),
    },
  };
}

const mostTabs = 6;

export function isLargeFamily(link: WorkspaceLink) {
  return link.pages.length > mostTabs;
}

function covers(pagePath: string, pathname: string) {
  if (pagePath === '/') {
    return pathname === '/';
  }
  return pathname === pagePath || pathname.startsWith(`${pagePath}/`);
}

export function whereYouAre(sections: readonly WorkspaceSection[], pathname: string): WhereYouAre | null {
  let best: WhereYouAre | null = null;
  for (const section of sections) {
    for (const link of section.links) {
      for (const page of link.pages) {
        if (covers(page.path, pathname) && (best === null || page.path.length > best.page.path.length)) {
          best = { section, link, page, exact: page.path === pathname };
        }
      }
    }
  }
  return best;
}

export const WorkspaceContext = createContext<Workspace | null>(null);

export function useWorkspace(): Workspace {
  const workspace = useContext(WorkspaceContext);
  if (workspace === null) {
    throw new Error('useWorkspace was called outside the studio shell');
  }
  return workspace;
}
