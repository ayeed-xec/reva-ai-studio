import { create } from 'zustand';
import { persist } from 'zustand/middleware';

interface ShellState {
  navOpen: boolean;
  navCollapsed: boolean;
  toggleNav: () => void;
  closeNav: () => void;
  toggleNavCollapsed: () => void;
}

export const useShellStore = create<ShellState>()(
  persist(
    (set) => ({
      navOpen: false,
      navCollapsed: false,
      toggleNav: () => {
        set((state) => ({ navOpen: !state.navOpen }));
      },
      closeNav: () => {
        set({ navOpen: false });
      },
      toggleNavCollapsed: () => {
        set((state) => ({ navCollapsed: !state.navCollapsed }));
      },
    }),
    { name: 'studio.shell', partialize: (state) => ({ navCollapsed: state.navCollapsed }) },
  ),
);
