import { useId } from 'react';
import { NavLink } from 'react-router';
import { Icon } from '../ui/Icon';
import type { WorkspaceSection } from './workspace';

interface SidebarProps {
  id: string;
  sections: readonly WorkspaceSection[];
  open: boolean;
  onNavigate: () => void;
}

const linkClass =
  'relative flex h-8.5 items-center gap-2.5 rounded-box border border-transparent px-2.5 text-sm text-text no-underline hover:bg-hover hover:text-ink aria-[current=page]:border-line aria-[current=page]:bg-bg aria-[current=page]:font-semibold aria-[current=page]:text-ink aria-[current=page]:before:absolute aria-[current=page]:before:inset-y-1.5 aria-[current=page]:before:-left-px aria-[current=page]:before:w-0.75 aria-[current=page]:before:rounded-pill aria-[current=page]:before:bg-brand';

function SidebarSection({ section, onNavigate }: { section: WorkspaceSection; onNavigate: () => void }) {
  const titleId = useId();
  return (
    <div>
      {section.title === null ? null : (
        <p id={titleId} className="px-2.5 pt-3 pb-1 text-xs font-semibold tracking-wide text-muted uppercase">
          {section.title}
        </p>
      )}
      <ul aria-labelledby={section.title === null ? undefined : titleId} className="flex flex-col gap-px">
        {section.links.map((link) => (
          <li key={`${link.plugin} ${link.path}`}>
            <NavLink to={link.path} end={link.path === '/'} onClick={onNavigate} className={linkClass}>
              <Icon name={link.icon} />
              {link.label}
            </NavLink>
          </li>
        ))}
      </ul>
    </div>
  );
}

export function Sidebar({ id, sections, open, onNavigate }: SidebarProps) {
  return (
    <nav
      id={id}
      aria-label="Studio"
      className={`${open ? 'flex' : 'hidden'} absolute inset-y-0 left-0 z-10 w-56 shrink-0 flex-col gap-px overflow-y-auto border-r border-line bg-side px-2 py-2.5 lg:static lg:flex`}
    >
      {sections.map((section) => (
        <SidebarSection key={section.title ?? ''} section={section} onNavigate={onNavigate} />
      ))}
    </nav>
  );
}
