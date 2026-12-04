import type { RefObject } from 'react';
import { Link } from 'react-router';
import type { Person } from '../api/client';
import { Button } from '../ui/Button';
import { Icon } from '../ui/Icon';
import { Pill } from '../ui/Pill';
import { initials } from './persona';
import revaLogo from './reva-university-logo.png';

interface TopBarProps {
  person: Person | undefined;
  navId: string;
  navOpen: boolean;
  onToggleNav: () => void;
  menuButton: RefObject<HTMLButtonElement>;
  onSignOut: () => void;
}

export function TopBar({ person, navId, navOpen, onToggleNav, menuButton, onSignOut }: TopBarProps) {
  return (
    <header className="z-30 flex h-13 shrink-0 items-center gap-3 border-t-3 border-b border-t-brand border-b-line bg-bg px-4 sm:gap-4">
      <button
        ref={menuButton}
        type="button"
        aria-label="Navigation menu"
        aria-controls={navId}
        aria-expanded={navOpen}
        onClick={onToggleNav}
        className="rounded-box p-1.5 text-ink hover:bg-hover md:hidden"
      >
        <Icon name="menu" />
      </button>
      <Link to="/" aria-label="REVA AI Studio home" className="flex min-w-0 items-center gap-3 rounded-box no-underline">
        <img src={revaLogo} alt="REVA University" width="251" height="30" className="h-6 w-auto shrink-0 brightness-0 sm:h-7.5" />
        <span className="hidden border-l border-line-strong pl-3 text-sm font-semibold whitespace-nowrap text-ink sm:inline">
          AI Studio
        </span>
      </Link>
      {person === undefined ? null : (
        <div className="ml-auto flex shrink-0 items-center gap-3">
          <span className="hidden items-center gap-2 sm:flex">
            <span className="text-sm font-medium text-ink">{person.display_name}</span>
            {person.roles.map((role) => (
              <Pill key={role}>{role}</Pill>
            ))}
          </span>
          <span
            aria-hidden="true"
            className="hidden size-7 sm:flex items-center justify-center rounded-pill bg-ink text-xs font-bold text-bg"
          >
            {initials(person.display_name)}
          </span>
          <Button onClick={onSignOut}>Sign out</Button>
        </div>
      )}
    </header>
  );
}
