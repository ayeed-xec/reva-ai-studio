import { useId } from 'react';
import { Link, useLocation } from 'react-router';
import { Icon } from '../ui/Icon';
import { whereYouAre, type WorkspaceLink, type WorkspaceSection } from './workspace';

interface SidebarProps {
  id: string;
  sections: readonly WorkspaceSection[];
  open: boolean;
  collapsed: boolean;
  onNavigate: () => void;
  onToggleCollapsed: () => void;
}

const focusRing = 'focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-action';

const linkClass = `relative flex h-9 items-center gap-2.5 rounded-box px-2.5 text-sm text-text no-underline hover:bg-hover hover:text-ink ${focusRing} aria-[current=page]:bg-tint aria-[current=page]:font-bold aria-[current=page]:text-ink aria-[current=page]:before:absolute aria-[current=page]:before:inset-y-1.5 aria-[current=page]:before:left-0 aria-[current=page]:before:w-0.75 aria-[current=page]:before:rounded-pill aria-[current=page]:before:bg-brand`;

interface SectionProps {
  section: WorkspaceSection;
  current: WorkspaceLink | undefined;
  collapsed: boolean;
  onNavigate: () => void;
}

function SidebarSection({ section, current, collapsed, onNavigate }: SectionProps) {
  const titleId = useId();
  return (
    <div>
      {section.title === null ? null : (
        <p
          id={titleId}
          className={`px-2.5 pt-4 pb-1 text-xs font-semibold tracking-widest text-muted uppercase ${collapsed ? 'md:hidden' : ''}`}
        >
          {section.title}
        </p>
      )}
      <ul
        aria-labelledby={section.title === null ? undefined : titleId}
        className={`flex flex-col gap-px ${collapsed && section.title !== null ? 'md:mt-3 md:border-t md:border-line md:pt-3' : ''}`}
      >
        {section.links.map((link) => (
          <li key={`${link.plugin} ${link.path}`}>
            <Link
              to={link.path}
              aria-current={link === current ? 'page' : undefined}
              onClick={onNavigate}
              title={collapsed ? link.label : undefined}
              className={`${linkClass} ${collapsed ? 'md:justify-center md:px-0' : ''}`}
            >
              <Icon name={link.icon} />
              <span className={collapsed ? 'md:sr-only' : ''}>{link.label}</span>
            </Link>
          </li>
        ))}
      </ul>
    </div>
  );
}

export function Sidebar({ id, sections, open, collapsed, onNavigate, onToggleCollapsed }: SidebarProps) {
  const { pathname } = useLocation();
  const current = whereYouAre(sections, pathname)?.link;
  const label = collapsed ? 'Expand navigation' : 'Collapse navigation';
  return (
    <nav
      id={id}
      aria-label="Studio"
      className={`${open ? 'flex' : 'hidden'} absolute inset-y-0 left-0 z-20 w-64 shrink-0 flex-col gap-px overflow-y-auto border-r border-line bg-side px-2 py-2.5 transition-[width] duration-200 motion-reduce:transition-none md:static md:flex ${collapsed ? 'md:w-14' : 'md:w-64'}`}
    >
      {sections.map((section) => (
        <SidebarSection key={section.title ?? ''} section={section} current={current} collapsed={collapsed} onNavigate={onNavigate} />
      ))}
      <button
        type="button"
        aria-label={label}
        aria-controls={id}
        aria-expanded={!collapsed}
        title={label}
        onClick={onToggleCollapsed}
        className={`mt-auto hidden h-9 items-center gap-2.5 rounded-box px-2.5 text-sm text-muted hover:bg-hover hover:text-ink md:flex ${collapsed ? 'md:justify-center md:px-0' : ''} ${focusRing}`}
      >
        <span className={`flex transition-transform duration-200 motion-reduce:transition-none ${collapsed ? 'rotate-180' : ''}`}>
          <Icon name="collapse" />
        </span>
        <span className={collapsed ? 'sr-only' : ''} aria-hidden="true">
          Collapse
        </span>
      </button>
    </nav>
  );
}
