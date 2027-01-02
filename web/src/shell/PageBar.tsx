import { createContext, useContext, type ReactNode } from 'react';
import { createPortal } from 'react-dom';
import { useShellStore } from './shellStore';

interface Slots {
  bar: HTMLElement | null;
  side: HTMLElement | null;
}

export const PageSlots = createContext<Slots>({ bar: null, side: null });

export function PageBar({ children }: { children: ReactNode }) {
  const { bar } = useContext(PageSlots);
  return bar === null
    ? null
    : createPortal(
        <div data-page-bar="" className="flex min-w-0 flex-1 items-center justify-between gap-4">
          {children}
        </div>,
        bar,
      );
}

export function PageSide({ children }: { children: ReactNode }) {
  const { side } = useContext(PageSlots);
  return side === null ? null : createPortal(children, side);
}

export interface SideStep {
  id: string;
  title: string;
  done: boolean;
}

interface PageStepsProps {
  label: string;
  steps: readonly SideStep[];
  current: string | null;
  onOpen: (id: string) => void;
}

export function PageSteps({ label, steps, current, onOpen }: PageStepsProps) {
  const { side } = useContext(PageSlots);
  const closeNav = useShellStore((state) => state.closeNav);
  return side === null
    ? null
    : createPortal(
        <ol aria-label={label} className="relative my-2 ml-5 flex flex-col">
          {steps.map((step, place) => {
            const last = place === steps.length - 1;
            const here = step.id === current;
            return (
              <li key={step.id} className="relative">
                {last ? null : (
                  <span aria-hidden="true" className={`absolute top-4.5 bottom-[-18px] left-[3.25px] w-[1.5px] ${step.done ? 'bg-brand' : 'bg-line-strong'}`} />
                )}
                <button
                  type="button"
                  aria-current={here ? 'step' : undefined}
                  onClick={() => {
                    closeNav();
                    onOpen(step.id);
                  }}
                  className="flex min-h-9 w-full items-center gap-3.5 rounded-box py-1.5 pr-2 text-left text-sm text-muted hover:text-ink aria-[current=step]:font-medium aria-[current=step]:text-ink"
                >
                  <span
                    aria-hidden="true"
                    className={`relative size-2 shrink-0 rounded-pill ring-4 ${
                      here ? 'bg-brand ring-brand/25' : step.done ? 'bg-brand ring-side' : 'bg-line-strong ring-side'
                    }`}
                  />
                  <span className="min-w-0">
                    {step.title}
                    {step.done ? <span className="sr-only"> Done</span> : null}
                  </span>
                </button>
              </li>
            );
          })}
        </ol>,
        side,
      );
}
