import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useCallback, useEffect, useId, useMemo, useRef, useState, type MouseEvent, type RefObject } from 'react';
import { Outlet, useLocation, useNavigate } from 'react-router';
import { signOut } from '../api/client';
import { Toaster } from '../ui/Toaster';
import { ErrorState, HelpContactContext, PageSkeleton } from '../ui/states';
import { describeNavFailure, isSignedOut } from './failure';
import { ConnectionNotice } from './ConnectionNotice';
import { Finder } from './Finder';
import { inboxPath } from './inbox';
import { InboxBell } from './InboxBell';
import { LeaveGuard } from './LeaveGuard';
import { PageSlots } from './PageBar';
import { PageTabs, PageTrail } from './PageTrail';
import type { StudioPlugin } from './plugin';
import { Sidebar } from './Sidebar';
import { SignIn } from './SignIn';
import { useCloseNavOnEscape } from './useCloseNavOnEscape';
import { useShellStore } from './shellStore';
import { TopBar } from './TopBar';
import { adminContactQuery } from './useRights';
import { useFinderKey } from './useFinderKey';
import { useShellNav } from './useShellNav';
import { buildWorkspace, WorkspaceContext } from './workspace';

function useFocusMainOnNavigation(main: RefObject<HTMLElement>) {
  const { pathname } = useLocation();
  const shownPath = useRef(pathname);
  useEffect(() => {
    if (shownPath.current !== pathname) {
      shownPath.current = pathname;
      main.current?.focus();
    }
  }, [pathname, main]);
}

function AdminContact() {
  const contact = useQuery(adminContactQuery).data;
  if (contact === undefined || contact === null) {
    return null;
  }
  return <p className="mt-auto pt-6 text-xs text-muted group-has-data-fill/main:hidden">To reach the AI Lab administrators: {contact}</p>;
}

export function Shell({ plugins }: { plugins: readonly StudioPlugin[] }) {
  const nav = useShellNav();
  const navId = useId();
  const main = useRef<HTMLElement>(null);
  const [bar, setBar] = useState<HTMLElement | null>(null);
  const [side, setSide] = useState<HTMLElement | null>(null);
  const slots = useMemo(() => ({ bar, side }), [bar, side]);
  const menuButton = useRef<HTMLButtonElement>(null);
  const navOpen = useShellStore((state) => state.navOpen);
  const toggleNav = useShellStore((state) => state.toggleNav);
  const closeNav = useShellStore((state) => state.closeNav);
  const navCollapsed = useShellStore((state) => state.navCollapsed);
  const toggleNavCollapsed = useShellStore((state) => state.toggleNavCollapsed);
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const leave = useMutation({
    mutationFn: signOut,
    onSuccess: async () => {
      await navigate('/', { state: { signedOut: true } });
      await queryClient.resetQueries();
    },
  });
  const contact = useQuery(adminContactQuery).data;
  const workspace = useMemo(
    () => (nav.data === undefined ? null : buildWorkspace(nav.data, plugins)),
    [nav.data, plugins],
  );
  const signedOut = nav.isError && nav.data === undefined && isSignedOut(nav.error);
  const cutOff = workspace !== null && nav.isError;
  const ended = cutOff && isSignedOut(nav.error);
  const [finding, setFinding] = useState(false);
  const openFinder = useCallback(() => {
    closeNav();
    setFinding(true);
  }, [closeNav]);
  useFinderKey(openFinder, workspace !== null);
  const { refetch } = nav;
  const recheck = useCallback(() => {
    void refetch().then((answer) => {
      if (answer.isSuccess) {
        void queryClient.invalidateQueries({ predicate: (query) => query.state.status === 'error' });
      }
    });
  }, [refetch, queryClient]);
  useEffect(() => {
    if (!cutOff) {
      return undefined;
    }
    window.addEventListener('focus', recheck);
    window.addEventListener('online', recheck);
    return () => {
      window.removeEventListener('focus', recheck);
      window.removeEventListener('online', recheck);
    };
  }, [cutOff, recheck]);
  useFocusMainOnNavigation(main);
  useCloseNavOnEscape(menuButton);

  function skipToContent(event: MouseEvent<HTMLAnchorElement>) {
    event.preventDefault();
    main.current?.focus();
  }

  function content() {
    if (nav.isError && nav.data === undefined) {
      if (isSignedOut(nav.error)) {
        return <SignIn />;
      }
      const failure = describeNavFailure(nav.error);
      return (
        <ErrorState
          title={failure.title}
          detail={failure.detail}
          onRetry={() => {
            void nav.refetch();
          }}
        />
      );
    }
    if (workspace === null) {
      return <PageSkeleton label="Loading your workspace" />;
    }
    return (
      <WorkspaceContext.Provider value={workspace}>
        <HelpContactContext.Provider value={contact ?? null}>
          <PageSlots.Provider value={slots}>
            <PageTabs />
            <Outlet />
          </PageSlots.Provider>
        </HelpContactContext.Provider>
      </WorkspaceContext.Provider>
    );
  }

  return (
    <div className="flex h-screen overflow-hidden bg-side">
      <a
        href="#main"
        onClick={skipToContent}
        className="sr-only rounded-box bg-bg px-3 py-2 text-sm font-medium text-action focus:not-sr-only focus:absolute focus:top-2 focus:left-2 focus:z-30"
      >
        Skip to content
      </a>
      {navOpen ? <div aria-hidden="true" onClick={closeNav} className="fixed inset-0 z-20 bg-ink/40 md:hidden" /> : null}
      {signedOut ? null : (
        <Sidebar
          id={navId}
          sections={workspace?.sections ?? []}
          open={navOpen}
          collapsed={navCollapsed}
          onNavigate={closeNav}
          onToggleCollapsed={toggleNavCollapsed}
          onSearch={workspace === null ? null : openFinder}
          slot={setSide}
        />
      )}
      <div
        className={`flex min-w-0 flex-1 flex-col overflow-hidden bg-bg ${signedOut ? '' : 'md:my-2.5 md:mr-2.5 md:rounded-panel md:shadow-cell'}`}
      >
        {signedOut ? null : (
        <TopBar
          person={nav.data?.person}
          navId={navId}
          navOpen={navOpen}
          onToggleNav={toggleNav}
          menuButton={menuButton}
          slot={setBar}
          tools={workspace?.paths.has(inboxPath) === true ? <InboxBell /> : null}
          onSignOut={() => {
            leave.mutate();
          }}
        >
          {workspace === null ? null : (
            <WorkspaceContext.Provider value={workspace}>
              <PageTrail />
            </WorkspaceContext.Provider>
          )}
        </TopBar>
        )}
        {cutOff ? <ConnectionNotice ended={ended} onRetry={recheck} /> : null}
        <main
          id="main"
          ref={main}
          tabIndex={-1}
          className="group/main relative flex min-h-0 min-w-0 flex-1 flex-col overflow-y-auto px-5 pt-4 pb-12 focus:outline-none has-data-fill:p-0 sm:px-8 lg:px-12 lg:pt-6 has-data-fill:overflow-hidden"
        >
          <div className="mx-auto flex w-full max-w-6xl flex-1 flex-col gap-7 group-has-data-fill/main:max-w-none group-has-data-fill/main:min-h-0">
            {content()}
            {workspace === null ? null : <AdminContact />}
          </div>
        </main>
      </div>
      {finding && workspace !== null ? (
        <Finder
          workspace={workspace}
          onClose={() => {
            setFinding(false);
          }}
        />
      ) : null}
      <LeaveGuard />
      <Toaster />
    </div>
  );
}
