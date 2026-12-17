import { useId, useRef, useState, type KeyboardEvent, type ReactNode } from 'react';

export interface TabItem {
  id: string;
  label: string;
  panel: ReactNode;
}

interface TabsProps {
  label: string;
  tabs: readonly TabItem[];
  initial?: string | undefined;
  selected?: string | undefined;
  onSelect?: ((id: string) => void) | undefined;
}

const keyOffsets: Partial<Record<string, (current: number, count: number) => number>> = {
  ArrowRight: (current) => current + 1,
  ArrowLeft: (current) => current - 1,
  Home: () => 0,
  End: (_current, count) => count - 1,
};

export function Tabs({ label, tabs, initial, selected: chosen, onSelect }: TabsProps) {
  const baseId = useId();
  const [ownIndex, setOwnIndex] = useState(() =>
    Math.max(
      tabs.findIndex((tab) => tab.id === initial),
      0,
    ),
  );
  const selectedIndex =
    chosen === undefined
      ? ownIndex
      : Math.max(
          tabs.findIndex((tab) => tab.id === chosen),
          0,
        );
  const setSelectedIndex = (index: number) => {
    setOwnIndex(index);
    const tab = tabs[index];
    if (tab !== undefined) {
      onSelect?.(tab.id);
    }
  };
  const tabButtons = useRef<(HTMLButtonElement | null)[]>([]);
  const selected = tabs[selectedIndex];

  function handleKeyDown(event: KeyboardEvent<HTMLDivElement>) {
    const offset = keyOffsets[event.key];
    if (offset === undefined) {
      return;
    }
    event.preventDefault();
    const next = (offset(selectedIndex, tabs.length) + tabs.length) % tabs.length;
    setSelectedIndex(next);
    tabButtons.current[next]?.focus();
  }

  return (
    <div className="flex flex-col gap-4">
      <div
        role="tablist"
        aria-label={label}
        tabIndex={-1}
        onKeyDown={handleKeyDown}
        className="inline-flex max-w-full gap-0.5 self-start overflow-x-auto rounded-box border border-line bg-hover p-0.5"
      >
        {tabs.map((tab, index) => (
          <button
            key={tab.id}
            ref={(element) => {
              tabButtons.current[index] = element;
            }}
            type="button"
            role="tab"
            id={`${baseId}-tab-${tab.id}`}
            aria-controls={`${baseId}-panel-${tab.id}`}
            aria-selected={index === selectedIndex}
            tabIndex={index === selectedIndex ? 0 : -1}
            onClick={() => {
              setSelectedIndex(index);
            }}
            className="whitespace-nowrap rounded-sm px-3 py-1.5 text-sm font-medium text-muted hover:bg-bg/60 hover:text-ink aria-selected:bg-bg aria-selected:text-ink aria-selected:shadow-card"
          >
            {tab.label}
          </button>
        ))}
      </div>
      {selected === undefined ? null : (
        <div role="tabpanel" id={`${baseId}-panel-${selected.id}`} aria-labelledby={`${baseId}-tab-${selected.id}`}>
          {selected.panel}
        </div>
      )}
    </div>
  );
}
