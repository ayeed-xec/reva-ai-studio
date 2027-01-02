import { useId } from 'react';
import { Link, useLocation } from 'react-router';
import { Icon } from '../ui/Icon';
import revaMark from './reva-mark.svg';
import revaLogo from './reva-university-logo.svg';
import { SidebarToggle } from './SidebarToggle';
import { onMac } from './useFinderKey';
import { isLargeFamily, whereYouAre, type WorkspaceLink, type WorkspacePage, type WorkspaceSection } from './workspace';

interface SidebarProps {
  id: string;
  sections: readonly WorkspaceSection[];
  open: boolean;
  collapsed: boolean;
  onNavigate: () => void;
  onToggleCollapsed: () => void;
  onSearch: (() => void) | null;
  slot: (element: HTMLElement | null) => void;
}

const focusRing = 'focus-visible:outline-2 focus-visible:-outline-offset-2 focus-visible:outline-action';

const linkClass = `relative flex h-10 items-center gap-3 rounded-box px-3 text-sm text-muted no-underline hover:text-ink ${focusRing} aria-[current=page]:bg-bg aria-[current=page]:font-medium aria-[current=page]:text-ink aria-[current=page]:shadow-card aria-[current=page]:[&>svg]:text-action`;

interface SectionProps {
  section: WorkspaceSection;
  current: WorkspaceLink | undefined;
  page: WorkspacePage | undefined;
  collapsed: boolean;
  onNavigate: () => void;
  slot: (element: HTMLElement | null) => void;
}

function SidebarSection({ section, current, page, collapsed, onNavigate, slot }: SectionProps) {
  const titleId = useId();
  return (
    <div>
      {section.title === null ? null : (
        <p
          id={titleId}
          className={`px-3 pt-7 pb-2 text-xs text-muted ${collapsed ? 'md:hidden' : ''}`}
        >
          {section.title}
        </p>
      )}
      <ul
        aria-labelledby={section.title === null ? undefined : titleId}
        className={`flex flex-col gap-px ${collapsed && section.title !== null ? 'md:mt-5' : ''}`}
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
            {link === current && isLargeFamily(link) ? (
              <ul aria-label={link.tabsLabel ?? link.label} className={`my-1 ml-5 flex flex-col border-l border-line-strong pl-3 max-md:hidden ${collapsed ? 'md:hidden' : ''}`}>
                {link.pages.map((member) => (
                  <li key={member.path}>
                    <Link
                      to={member.path}
                      aria-current={member === page ? 'page' : undefined}
                      onClick={onNavigate}
                      className={`flex min-h-8 items-center rounded-box px-3 py-1 text-sm text-muted no-underline hover:text-ink ${focusRing} aria-[current=page]:font-medium aria-[current=page]:text-action`}
                    >
                      {member.label}
                    </Link>
                  </li>
                ))}
              </ul>
            ) : null}
            {link === current ? <div ref={slot} className={collapsed ? 'md:hidden' : ''} /> : null}
          </li>
        ))}
      </ul>
    </div>
  );
}

export function Sidebar({ id, sections, open, collapsed, onNavigate, onToggleCollapsed, onSearch, slot }: SidebarProps) {
  const { pathname } = useLocation();
  const where = whereYouAre(sections, pathname);
  const label = collapsed ? 'Expand navigation' : 'Collapse navigation';
  return (
    <nav
      id={id}
      aria-label="Studio"
      className={`${open ? 'flex' : 'hidden'} fixed inset-y-0 left-0 z-30 w-72 shrink-0 flex-col overflow-y-auto bg-side shadow-pop px-3 py-3 motion-safe:transition-[width] motion-safe:duration-200 md:static md:z-auto md:flex md:shadow-none ${collapsed ? 'md:w-17' : 'md:w-64'}`}
    >
      <div className={`mb-5 flex items-center justify-between gap-2 pt-1 ${collapsed ? 'md:flex-col' : ''}`}>
        <Link to="/" aria-label="REVA AI Studio home" onClick={onNavigate} className="flex min-w-0 items-center rounded-box px-1 no-underline">
          <span className={collapsed ? 'md:hidden' : ''}>
            <img src={revaLogo} alt="REVA University" width="108" height="30" className="h-8 w-auto" />
            <span className="sr-only">AI Studio</span>
          </span>
          {collapsed ? <img src={revaMark} alt="" width="28" height="28" className="hidden size-7 md:block" /> : null}
        </Link>
        <SidebarToggle label={label} controls={id} collapsed={collapsed} onToggle={onToggleCollapsed} />
      </div>
      {onSearch === null ? null : (
        <button
          type="button"
          onClick={onSearch}
          aria-label="Search"
          aria-keyshortcuts={onMac ? 'Meta+K' : 'Control+K'}
          title={collapsed ? 'Search' : undefined}
          className={`mb-3 flex h-10 shrink-0 items-center gap-3 rounded-box bg-hover px-3 text-sm text-muted hover:text-ink ${focusRing} ${collapsed ? 'md:justify-center md:px-0' : ''}`}
        >
          <Icon name="search" />
          <span className={`flex flex-1 items-center justify-between ${collapsed ? 'md:hidden' : ''}`}>
            Search
            <kbd className="font-sans text-xs max-md:hidden">{onMac ? '⌘K' : 'Ctrl K'}</kbd>
          </span>
        </button>
      )}
      {sections.map((section) => (
        <SidebarSection key={section.title ?? ''} section={section} current={where?.link} page={where?.page} collapsed={collapsed} onNavigate={onNavigate} slot={slot} />
      ))}
    </nav>
  );
}
