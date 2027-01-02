import type { ReactNode, RefObject } from 'react';
import type { Person } from '../api/client';
import { Icon } from '../ui/Icon';
import { MenuButton } from '../ui/Menu';
import { Pill } from '../ui/Pill';
import { initials } from './persona';

interface TopBarProps {
  person: Person | undefined;
  navId: string;
  navOpen: boolean;
  onToggleNav: () => void;
  menuButton: RefObject<HTMLButtonElement>;
  onSignOut: () => void;
  slot: (element: HTMLElement | null) => void;
  tools?: ReactNode;
  children: ReactNode;
}

export function TopBar({
  person,
  navId,
  navOpen,
  onToggleNav,
  menuButton,
  onSignOut,
  slot,
  tools,
  children,
}: TopBarProps) {
  return (
    <header className="z-10 flex h-16 shrink-0 items-center gap-3 bg-bg px-4 sm:pr-4 sm:pl-7">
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
        <div ref={slot} className="group/bar flex min-w-0 flex-1 items-center">
          {children}
        </div>
      {person === undefined ? null : (
        <div className="ml-auto flex shrink-0 items-center gap-2">
          {tools}
          <MenuButton
            accessibleName={`Account menu for ${person.display_name}`}
            buttonClassName="flex items-center gap-2 rounded-pill py-1 pr-2 pl-1 text-ink hover:bg-hover"
            label={
              <>
                <span
                  aria-hidden="true"
                  className="flex size-9 items-center justify-center rounded-pill bg-ink text-xs font-medium text-bg"
                >
                  {initials(person.display_name)}
                </span>
                <span className="sr-only">{person.display_name}</span>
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
              { kind: 'link', label: 'Help', to: '/help' },
              { label: 'Sign out', onSelect: onSignOut },
            ]}
          />
        </div>
      )}
    </header>
  );
}
