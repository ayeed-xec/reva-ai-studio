import { create } from 'zustand';

interface ShellState {
  navOpen: boolean;
  toggleNav: () => void;
  closeNav: () => void;
}

export const useShellStore = create<ShellState>()((set) => ({
  navOpen: false,
  toggleNav: () => {
    set((state) => ({ navOpen: !state.navOpen }));
  },
  closeNav: () => {
    set({ navOpen: false });
  },
}));
