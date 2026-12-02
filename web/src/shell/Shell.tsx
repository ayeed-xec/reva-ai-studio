import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useEffect, useId, useMemo, useRef, type MouseEvent, type RefObject } from 'react';
import { Outlet, useLocation } from 'react-router';
import { signOut } from '../api/client';
import { Toaster } from '../ui/Toaster';
import { ErrorState, LoadingState } from '../ui/states';
import { describeNavFailure, isSignedOut } from './failure';
import type { StudioPlugin } from './plugin';
import { Sidebar } from './Sidebar';
import { SignIn } from './SignIn';
import { useShellStore } from './shellStore';
import { TopBar } from './TopBar';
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

function useCloseNavOnEscape(menuButton: RefObject<HTMLButtonElement>) {
  const navOpen = useShellStore((state) => state.navOpen);
  const closeNav = useShellStore((state) => state.closeNav);
  useEffect(() => {
    if (!navOpen) {
      return undefined;
    }
    function closeOnEscape(event: globalThis.KeyboardEvent) {
      if (event.key === 'Escape') {
        closeNav();
        menuButton.current?.focus();
      }
    }
    document.addEventListener('keydown', closeOnEscape);
    return () => {
      document.removeEventListener('keydown', closeOnEscape);
    };
  }, [navOpen, closeNav, menuButton]);
}

export function Shell({ plugins }: { plugins: readonly StudioPlugin[] }) {
  const nav = useShellNav();
  const navId = useId();
  const main = useRef<HTMLElement>(null);
  const menuButton = useRef<HTMLButtonElement>(null);
  const navOpen = useShellStore((state) => state.navOpen);
  const toggleNav = useShellStore((state) => state.toggleNav);
  const closeNav = useShellStore((state) => state.closeNav);
  const queryClient = useQueryClient();
  const leave = useMutation({
    mutationFn: signOut,
    onSuccess: () => queryClient.resetQueries(),
  });
  const workspace = useMemo(
    () => (nav.data === undefined ? null : buildWorkspace(nav.data, plugins)),
    [nav.data, plugins],
  );
  useFocusMainOnNavigation(main);
  useCloseNavOnEscape(menuButton);

  function skipToContent(event: MouseEvent<HTMLAnchorElement>) {
    event.preventDefault();
    main.current?.focus();
  }

  function content() {
    if (nav.isError) {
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
      return <LoadingState label="Loading your workspace" />;
    }
    return (
      <WorkspaceContext.Provider value={workspace}>
        <Outlet />
      </WorkspaceContext.Provider>
    );
  }

  return (
    <div className="flex min-h-screen flex-col">
      <a
        href="#main"
        onClick={skipToContent}
        className="sr-only rounded-box bg-bg px-3 py-2 text-sm font-medium text-action focus:not-sr-only focus:absolute focus:top-2 focus:left-2 focus:z-30"
      >
        Skip to content
      </a>
      <TopBar
        person={nav.data?.person}
        navId={navId}
        navOpen={navOpen}
        onToggleNav={toggleNav}
        menuButton={menuButton}
        onSignOut={() => {
          leave.mutate();
        }}
      />
      <div className="relative flex flex-1">
        <Sidebar id={navId} sections={workspace?.sections ?? []} open={navOpen} onNavigate={closeNav} />
        <main
          id="main"
          ref={main}
          tabIndex={-1}
          className="flex min-w-0 flex-1 flex-col gap-4 px-6 pt-4 pb-7 focus:outline-none"
        >
          {content()}
        </main>
      </div>
      <Toaster />
    </div>
  );
}
