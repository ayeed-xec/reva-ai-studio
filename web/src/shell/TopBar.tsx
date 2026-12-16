import type { RefObject } from 'react';
import { Link } from 'react-router';
import type { Person } from '../api/client';
import { Icon } from '../ui/Icon';
import { MenuButton } from '../ui/Menu';
import { Pill } from '../ui/Pill';
import { initials } from './persona';
import revaLogo from './reva-university-logo.svg';

interface TopBarProps {
  person: Person | undefined;
  navId: string;
  navOpen: boolean;
  onToggleNav: () => void;
  menuButton: RefObject<HTMLButtonElement | null>;
  onSignOut: () => void;
  showNavToggle?: boolean;
}

export function TopBar({
  person,
  navId,
  navOpen,
  onToggleNav,
  menuButton,
  onSignOut,
  showNavToggle = true,
}: TopBarProps) {
  return (
    <header className="z-30 flex h-13 shrink-0 items-center gap-3 border-t-3 border-b border-t-brand border-b-line bg-bg px-4 sm:gap-4">
      {showNavToggle ? (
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
      ) : null}
      <Link
        to="/"
        aria-label="REVA AI Studio home"
        className="flex min-w-0 items-center gap-3 rounded-box no-underline"
      >
        <img src={revaLogo} alt="REVA University" width="108" height="30" className="h-7 w-auto shrink-0 sm:h-9" />
        <span className="hidden border-l border-line-strong pl-3 text-sm font-semibold whitespace-nowrap text-ink sm:inline">
          AI Studio
        </span>
      </Link>
      {person === undefined ? null : (
        <div className="ml-auto flex shrink-0 items-center">
          <MenuButton
            accessibleName={`Account menu for ${person.display_name}`}
            buttonClassName="flex items-center gap-2 rounded-pill py-1 pr-2 pl-1 text-ink hover:bg-hover"
            label={
              <>
                <span
                  aria-hidden="true"
                  className="flex size-8 items-center justify-center rounded-pill bg-tint text-xs font-bold text-action ring-1 ring-brand/30"
                >
                  {initials(person.display_name)}
                </span>
                <span className="hidden max-w-48 truncate text-sm font-medium sm:inline">{person.display_name}</span>
                {person.roles.slice(0, 1).map((role) => (
                  <span key={role} className="hidden lg:inline-flex">
                    <Pill>{role}</Pill>
                  </span>
                ))}
              </>
            }
            header={
              <div className="flex flex-col gap-1">
                <span className="text-sm font-semibold text-ink">{person.display_name}</span>
                {person.roles.length === 0 ? null : (
                  <span className="flex flex-wrap gap-1">
                    {person.roles.map((role) => (
                      <Pill key={role}>{role}</Pill>
                    ))}
                  </span>
                )}
              </div>
            }
            items={[
              { kind: 'link', label: 'My account', to: '/account' },
              { label: 'Sign out', onSelect: onSignOut },
            ]}
          />
        </div>
      )}
    </header>
  );
}
