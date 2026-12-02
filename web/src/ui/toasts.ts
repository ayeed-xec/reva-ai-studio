import { create } from 'zustand';

export type ToastTone = 'ok' | 'err' | 'info';

export interface Toast {
  id: number;
  message: string;
  tone: ToastTone;
}

interface ToastState {
  toasts: readonly Toast[];
  issued: number;
  show: (message: string, tone: ToastTone) => void;
  dismiss: (id: number) => void;
}

export const useToasts = create<ToastState>()((set) => ({
  toasts: [],
  issued: 0,
  show: (message, tone) => {
    set((state) => ({
      issued: state.issued + 1,
      toasts: [...state.toasts, { id: state.issued + 1, message, tone }],
    }));
  },
  dismiss: (id) => {
    set((state) => ({ toasts: state.toasts.filter((toast) => toast.id !== id) }));
  },
}));
