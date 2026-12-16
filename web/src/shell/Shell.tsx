import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import {
  useEffect,
  useId,
  useMemo,
  useRef,
  type MouseEvent,
  type RefObject,
} from "react";
import { Outlet, useLocation, useNavigate } from "react-router";
import { signOut } from "../api/client";
import { Toaster } from "../ui/Toaster";
import { ErrorState, HelpContactContext, PageSkeleton } from "../ui/states";
import { describeNavFailure, isSignedOut } from "./failure";
import { PageTrail } from "./PageTrail";
import type { StudioPlugin } from "./plugin";
import { Sidebar } from "./Sidebar";
import { SignIn } from "./SignIn";
import { useShellStore } from "./shellStore";
import { TopBar } from "./TopBar";
import { adminContactQuery } from "./useRights";
import { useShellNav } from "./useShellNav";
import { buildWorkspace, WorkspaceContext } from "./workspace";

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
      if (event.key === "Escape") {
        closeNav();
        menuButton.current?.focus();
      }
    }
    document.addEventListener("keydown", closeOnEscape);
    return () => {
      document.removeEventListener("keydown", closeOnEscape);
    };
  }, [navOpen, closeNav, menuButton]);
}

function AdminContact() {
  const contact = useQuery(adminContactQuery).data;
  if (contact === undefined || contact === null) {
    return null;
  }
  return (
    <p className="mt-auto pt-6 text-xs text-muted">
      To reach the AI Lab administrators: {contact}
    </p>
  );
}

export function Shell({ plugins }: { plugins: readonly StudioPlugin[] }) {
  const nav = useShellNav();
  const navId = useId();
  const main = useRef<HTMLElement>(null);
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
      await navigate("/", { state: { signedOut: true } });
      await queryClient.resetQueries();
    },
  });
  const contact = useQuery(adminContactQuery).data;
  const workspace = useMemo(
    () => (nav.data === undefined ? null : buildWorkspace(nav.data, plugins)),
    [nav.data, plugins],
  );
  const signedOut = nav.isError && isSignedOut(nav.error);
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
      return <PageSkeleton label="Loading your workspace" />;
    }
    return (
      <WorkspaceContext.Provider value={workspace}>
        <HelpContactContext.Provider value={contact ?? null}>
          <PageTrail />
          <Outlet />
        </HelpContactContext.Provider>
      </WorkspaceContext.Provider>
    );
  }

  return (
    <div className="flex h-screen flex-col overflow-hidden">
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
        showNavToggle={!signedOut}
        onSignOut={() => {
          leave.mutate();
        }}
      />
      <div className="relative flex min-h-0 flex-1">
        {navOpen ? (
          <div
            aria-hidden="true"
            onClick={closeNav}
            className="absolute inset-0 z-10 bg-ink/40 md:hidden"
          />
        ) : null}
        {signedOut ? null : (
          <Sidebar
            id={navId}
            sections={workspace?.sections ?? []}
            open={navOpen}
            collapsed={navCollapsed}
            onNavigate={closeNav}
            onToggleCollapsed={toggleNavCollapsed}
          />
        )}
        <main
          id="main"
          ref={main}
          tabIndex={-1}
          className="flex min-w-0 flex-1 flex-col overflow-y-auto bg-canvas px-4 pt-5 pb-8 focus:outline-none sm:px-6"
        >
          <div className="mx-auto flex w-full max-w-7xl flex-1 flex-col gap-5">
            {content()}
            {workspace === null ? null : <AdminContact />}
          </div>
        </main>
      </div>
      <Toaster />
    </div>
  );
}
