import { createContext, useContext, type ComponentType } from 'react';
import type { Person, ShellNav } from '../api/client';
import type { IconName } from '../ui/Icon';
import { isLearnerOnly, navGroupOrder, navPlaces, placeOf, type NavPlace } from './navMap';
import type { NotebookPanelProps, StudioPlugin } from './plugin';

export interface WorkspacePage {
  path: string;
  label: string;
  tab: string | null;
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
  plugins: ReadonlySet<string>;
  off: ReadonlySet<string>;
  panels: WorkspacePanels;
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
  label: string;
  icon: IconName;
  serverSection: string | null;
  place: NavPlace | undefined;
}

const lastGroup = navGroupOrder.length - 1;

function linkKey(plugin: string, path: string) {
  return `${plugin} ${path}`;
}

function placeRank(entry: Entry) {
  return entry.place === undefined ? navPlaces.length : navPlaces.findIndex((place) => place.path === entry.place?.path);
}

function sectionTitleOf(entry: Entry) {
  return entry.place?.group ?? entry.serverSection;
}

function sectionRank(title: string | null, firstSeen: number) {
  if (title === null) {
    return -1;
  }
  const known = navGroupOrder.findIndex((group) => group === title);
  if (known === -1) {
    return lastGroup + firstSeen / 1000;
  }
  return known === lastGroup ? navGroupOrder.length : known;
}

interface LinkDraft extends WorkspaceLink {
  pages: WorkspacePage[];
}

function linksOf(entries: readonly Entry[]): WorkspaceLink[] {
  const links: LinkDraft[] = [];
  const families = new Map<string, LinkDraft>();
  for (const entry of [...entries].sort((left, right) => placeRank(left) - placeRank(right))) {
    const family = entry.place?.family;
    const page = { path: entry.path, label: entry.place?.label ?? entry.label, tab: entry.place?.tab ?? null };
    const existing = family === undefined ? undefined : families.get(family.label);
    if (existing !== undefined) {
      existing.pages.push(page);
      continue;
    }
    const link: LinkDraft = {
      plugin: entry.plugin,
      path: entry.path,
      label: family?.label ?? page.label,
      icon: entry.icon,
      pages: [page],
      tabsLabel: family?.tabsLabel ?? null,
    };
    if (family !== undefined) {
      families.set(family.label, link);
    }
    links.push(link);
  }
  return links.map((link) => {
    const [only] = link.pages;
    return link.pages.length === 1 && only !== undefined ? { ...link, label: only.label, tabsLabel: null } : link;
  });
}

export function buildWorkspace(nav: ShellNav, plugins: readonly StudioPlugin[]): Workspace {
  const icons = new Map(plugins.flatMap((plugin) => plugin.nav.map((item) => [linkKey(plugin.id, item.path), item.icon])));
  const learnerOnly = isLearnerOnly(nav.person.roles);
  const entries: Entry[] = nav.sections.flatMap((section) =>
    section.entries.flatMap((entry) => {
      const icon = icons.get(linkKey(entry.plugin, entry.path));
      if (icon === undefined) {
        return [];
      }
      const place = section.title === null ? undefined : placeOf(entry.path, learnerOnly);
      return [{ plugin: entry.plugin, path: entry.path, label: entry.label, icon, serverSection: section.title, place }];
    }),
  );
  const titles: (string | null)[] = [];
  for (const entry of entries) {
    const title = sectionTitleOf(entry);
    if (!titles.includes(title)) {
      titles.push(title);
    }
  }
  const sections = titles
    .map((title, firstSeen) => ({ title, rank: sectionRank(title, firstSeen) }))
    .sort((left, right) => left.rank - right.rank)
    .map(({ title }) => ({ title, links: linksOf(entries.filter((entry) => sectionTitleOf(entry) === title)) }));
  return {
    person: nav.person,
    sections,
    plugins: new Set(entries.map((entry) => entry.plugin)),
    off: new Set(nav.off ?? []),
    panels: {
      datasets: plugins.flatMap((plugin) => (plugin.panels?.datasets === undefined ? [] : [plugin.panels.datasets])),
      notebook: plugins.flatMap((plugin) => (plugin.panels?.notebook === undefined ? [] : [plugin.panels.notebook])),
    },
  };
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
