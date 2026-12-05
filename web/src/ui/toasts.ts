import { create } from 'zustand';

export type ToastTone = 'ok' | 'err' | 'info';

export interface ToastAction {
  label: string;
  run: () => void;
}

export interface ToastOptions {
  action?: ToastAction;
  lifetimeMs?: number;
}

export interface Toast extends ToastOptions {
  id: number;
  message: string;
  tone: ToastTone;
}

interface ToastState {
  toasts: readonly Toast[];
  issued: number;
  show: (message: string, tone: ToastTone, options?: ToastOptions) => void;
  dismiss: (id: number) => void;
}

export const useToasts = create<ToastState>()((set) => ({
  toasts: [],
  issued: 0,
  show: (message, tone, options = {}) => {
    set((state) => ({
      issued: state.issued + 1,
      toasts: [...state.toasts, { ...options, id: state.issued + 1, message, tone }],
    }));
  },
  dismiss: (id) => {
    set((state) => ({ toasts: state.toasts.filter((toast) => toast.id !== id) }));
  },
}));
