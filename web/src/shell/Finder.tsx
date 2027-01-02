import { useQueries } from '@tanstack/react-query';
import { useEffect, useId, useRef, useState, type KeyboardEvent } from 'react';
import { useNavigate } from 'react-router';
import { Dialog } from '../ui/Dialog';
import { Icon } from '../ui/Icon';
import type { FindItem } from './plugin';
import type { Workspace } from './workspace';

interface FindGroup {
  title: string;
  items: readonly FindItem[];
}

const shownPerGroup = 8;

const help: FindItem = { label: 'Help', words: 'guide support contact how', to: '/help' };

function pagesOf(workspace: Workspace): FindItem[] {
  const pages = workspace.sections.flatMap((section) =>
    section.links.flatMap((link) =>
      link.pages.map((page): FindItem => ({
        label: page.label,
        detail: page.label === link.label ? undefined : link.label,
        words: page.words,
        to: page.path,
      })),
    ),
  );
  return [...pages, help];
}

export function matching(items: readonly FindItem[], text: string): FindItem[] {
  const words = text.toLowerCase().split(/\s+/).filter(Boolean);
  const first = words.join(' ');
  return items
    .filter((item) => {
      const all = `${item.label} ${item.detail ?? ''} ${item.words ?? ''}`.toLowerCase();
      return words.every((word) => all.includes(word));
    })
    .map((item, place) => ({ item, place, far: item.label.toLowerCase().includes(first) ? 0 : 1 }))
    .sort((a, b) => a.far - b.far || a.place - b.place)
    .map(({ item }) => item);
}

export function Finder({ workspace, onClose }: { workspace: Workspace; onClose: () => void }) {
  const [text, setText] = useState('');
  const [at, setAt] = useState(0);
  const navigate = useNavigate();
  const listId = useId();
  const list = useRef<HTMLDivElement>(null);
  const sources = workspace.find;
  const found = useQueries({
    queries: sources.map((source) => ({ queryKey: [...source.key, 'find'], queryFn: source.load, staleTime: 60 * 1000 })),
  });
  const searching = text.trim() !== '';
  const groups: FindGroup[] = [
    { title: 'Pages', items: matching(pagesOf(workspace), text) },
    ...(searching ? sources.map((source, place) => ({ title: source.title, items: matching(found[place]?.data ?? [], text) })) : []),
  ]
    .map((group) => ({ ...group, items: searching ? group.items.slice(0, shownPerGroup) : group.items }))
    .filter((group) => group.items.length > 0);
  const options = groups.flatMap((group) => group.items);
  const current = options.length === 0 ? -1 : Math.min(at, options.length - 1);
  const waiting = searching && found.some((query) => query.isPending);
  const failed = searching && found.some((query) => query.isError);
  const optionId = (place: number) => `${listId}-${String(place)}`;

  useEffect(() => {
    list.current?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest' });
  }, [current, text]);

  function open(item: FindItem | undefined) {
    if (item !== undefined) {
      onClose();
      void navigate(item.to);
    }
  }

  function onKey(event: KeyboardEvent<HTMLInputElement>) {
    if (event.nativeEvent.isComposing) {
      return;
    }
    if (event.key === 'ArrowDown' || event.key === 'ArrowUp') {
      event.preventDefault();
      if (options.length > 0) {
        setAt((current + (event.key === 'ArrowDown' ? 1 : -1) + options.length) % options.length);
      }
    } else if (event.key === 'Enter') {
      event.preventDefault();
      open(options[current]);
    }
  }

  let place = -1;
  return (
    <Dialog title="Search" onClose={onClose} wide>
      <div className="flex h-11 items-center gap-3 rounded-box bg-side px-4 text-muted focus-within:outline-2 focus-within:outline-action">
        <Icon name="search" />
        <input
          type="text"
          role="combobox"
          aria-label={`Search ${['pages', ...sources.map((source) => source.title.toLowerCase())].join(', ')}`}
          aria-expanded={options.length > 0}
          aria-controls={listId}
          aria-autocomplete="list"
          aria-activedescendant={current === -1 ? undefined : optionId(current)}
          autoComplete="off"
          spellCheck={false}
          placeholder={`Find ${['a page', ...sources.map((source) => source.one)].join(' or ')}`}
          value={text}
          onChange={(event) => {
            setText(event.target.value);
            setAt(0);
          }}
          onKeyDown={onKey}
          className="min-w-0 flex-1 bg-transparent text-base text-ink outline-none focus-visible:shadow-none"
        />
      </div>
      <div ref={list} id={listId} role="listbox" aria-label="Results" className="h-80 overflow-y-auto">
        {groups.map((group) => (
          <div key={group.title} role="group" aria-label={group.title} className="pb-3">
            <p aria-hidden="true" className="px-3 pt-1 pb-1.5 text-xs text-muted">
              {group.title}
            </p>
            {group.items.map((item) => {
              place += 1;
              const here = place;
              return (
                <div
                  key={item.to}
                  id={optionId(here)}
                  role="option"
                  tabIndex={-1}
                  aria-selected={here === current}
                  onMouseMove={() => {
                    setAt(here);
                  }}
                  onClick={() => {
                    open(item);
                  }}
                  onKeyDown={() => undefined}
                  className="flex cursor-pointer items-baseline justify-between gap-4 rounded-box px-3 py-2 text-base text-ink aria-selected:bg-hover"
                >
                  <span className="min-w-0 truncate">{item.label}</span>
                  {item.detail === undefined ? null : <span className="max-w-[45%] shrink-0 truncate text-sm text-muted">{item.detail}</span>}
                </div>
              );
            })}
          </div>
        ))}
        <p role="status" className="px-3 py-2 text-sm text-muted">
          {waiting ? 'Searching' : failed ? 'Some results could not be loaded.' : options.length === 0 ? 'Nothing found. Try another word.' : ''}
        </p>
      </div>
    </Dialog>
  );
}
