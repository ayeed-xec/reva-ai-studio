import { useEffect } from 'react';

export const onMac = /Mac|iPhone|iPad/.test(navigator.userAgent);

export function useFinderKey(open: () => void, ready: boolean) {
  useEffect(() => {
    if (!ready) {
      return undefined;
    }
    const onKey = (event: KeyboardEvent) => {
      const held = onMac ? event.metaKey && !event.ctrlKey : event.ctrlKey && !event.metaKey;
      if (held && !event.shiftKey && !event.altKey && event.key.toLowerCase() === 'k' && document.querySelector('[role="dialog"]') === null) {
        event.preventDefault();
        open();
      }
    };
    document.addEventListener('keydown', onKey);
    return () => {
      document.removeEventListener('keydown', onKey);
    };
  }, [open, ready]);
}
