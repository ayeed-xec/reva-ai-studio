import { useEffect, type RefObject } from 'react';
import { useShellStore } from './shellStore';

export function useCloseNavOnEscape(menuButton: RefObject<HTMLButtonElement | null> | null) {
  const navOpen = useShellStore((state) => state.navOpen);
  const closeNav = useShellStore((state) => state.closeNav);
  useEffect(() => {
    if (!navOpen) {
      return undefined;
    }
    function closeOnEscape(event: globalThis.KeyboardEvent) {
      if (event.key === 'Escape') {
        closeNav();
        menuButton?.current?.focus();
      }
    }
    document.addEventListener('keydown', closeOnEscape);
    return () => {
      document.removeEventListener('keydown', closeOnEscape);
    };
  }, [navOpen, closeNav, menuButton]);
}
