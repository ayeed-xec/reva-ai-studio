import { useEffect } from 'react';
import { useBlocker } from 'react-router';
import { ConfirmDialog } from '../ui/Dialog';
import { useUnsavedForms } from './unsaved';

export function LeaveGuard() {
  const edited = useUnsavedForms((state) => state.forms.size > 0);
  const blocker = useBlocker(({ currentLocation, nextLocation }) => edited && currentLocation.pathname !== nextLocation.pathname);
  useEffect(() => {
    if (!edited) {
      return undefined;
    }
    const warn = (event: BeforeUnloadEvent) => {
      event.preventDefault();
    };
    window.addEventListener('beforeunload', warn);
    return () => {
      window.removeEventListener('beforeunload', warn);
    };
  }, [edited]);
  return blocker.state === 'blocked' ? (
    <ConfirmDialog
      title="Leave without saving?"
      detail="What you changed on this page is not saved yet."
      confirm="Leave without saving"
      dismiss="Stay on this page"
      onConfirm={() => {
        blocker.proceed();
      }}
      onClose={() => {
        blocker.reset();
      }}
    />
  ) : null;
}
