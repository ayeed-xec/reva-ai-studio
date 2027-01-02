import { useEffect, useRef, type KeyboardEvent } from 'react';
import { Select } from '../../ui/Field';
import { formatDate } from '../../ui/formatDate';
import type { ReviewRow } from './api';
import { pointsText, shortState } from './display';
import { SearchField } from './SearchField';
import { matchesShow, type Show } from './studentFilter';

const SEARCH_FROM = 9;

const showNames: readonly { value: Show; label: string }[] = [
  { value: 'all', label: 'Everyone' },
  { value: 'check', label: 'Stopped or too slow' },
  { value: 'late', label: 'Late' },
  { value: 'changed', label: 'Score changed' },
];

function Student({ row, selected, onSelect }: { row: ReviewRow; selected: boolean; onSelect: () => void }) {
  const button = useRef<HTMLButtonElement>(null);
  const failed = row.state === 'stopped' || row.state === 'timed_out';
  useEffect(() => {
    const list = button.current?.closest('ul');
    if (!selected || button.current === null || list === null || list === undefined) {
      return;
    }
    const { top, bottom } = button.current.getBoundingClientRect();
    const frame = list.getBoundingClientRect();
    if (top < frame.top) {
      list.scrollTop -= frame.top - top + 8;
    } else if (bottom > frame.bottom) {
      list.scrollTop += bottom - frame.bottom + 8;
    }
  }, [selected]);
  return (
    <button
      ref={button}
      type="button"
      aria-pressed={selected}
      onClick={onSelect}
      onKeyDown={moveFocus}
      className="flex w-full items-center justify-between gap-3 rounded-box px-4 py-3 text-left hover:bg-hover aria-pressed:bg-hover"
    >
      <span className="flex min-w-0 flex-col gap-0.5">
        <span className="truncate text-base font-medium text-ink">
          <span className="sr-only">Review</span> {row.student_name}
        </span>
        <span className={`text-sm ${row.late ? 'text-warn' : 'text-muted'}`}>
          {`${row.late ? 'Late, ' : ''}${formatDate(row.submitted_at)}`}
        </span>
      </span>
      {row.points === null ? (
        <span className="shrink-0 text-sm text-muted">{shortState(row.state)}</span>
      ) : (
        <span className="flex shrink-0 flex-col items-end text-sm">
          <span className="font-medium text-ink tabular-nums">{pointsText(row.points, row.points_possible)}</span>
          {row.adjusted ? (
            <span className="text-muted">Changed</span>
          ) : failed ? (
            <span className="text-warn">{shortState(row.state)}</span>
          ) : null}
        </span>
      )}
    </button>
  );
}

interface StudentListProps {
  submissions: readonly ReviewRow[];
  shown: readonly ReviewRow[];
  selected: string | undefined;
  show: Show;
  search: string;
  onShow: (show: Show) => void;
  onSearch: (search: string) => void;
  onSelect: (id: string) => void;
}

function moveFocus(event: KeyboardEvent<HTMLButtonElement>) {
  const step = event.key === 'ArrowDown' ? 1 : event.key === 'ArrowUp' ? -1 : 0;
  if (step === 0) {
    return;
  }
  const buttons = [...(event.currentTarget.closest('ul')?.querySelectorAll('button') ?? [])];
  const place = buttons.indexOf(event.currentTarget);
  event.preventDefault();
  buttons[place + step]?.focus();
}

export function StudentList({ submissions, shown, selected, show, search, onShow, onSearch, onSelect }: StudentListProps) {
  const options = showNames
    .map(({ value, label }) => ({ value, label, count: submissions.filter((row) => matchesShow(row, value)).length }))
    .filter(({ value, count }) => value === 'all' || value === show || count > 0)
    .map(({ value, label, count }) => ({ value, label: `${label} (${String(count)})` }));
  return (
    <div className="flex min-w-0 flex-col gap-3 lg:sticky lg:top-6">
      {submissions.length < SEARCH_FROM ? null : (
        <SearchField label="Find a student" placeholder="Find a student" value={search} onChange={onSearch} />
      )}
      {options.length < 2 ? null : (
        <Select
          aria-label="Show"
          value={show}
          options={options}
          onChange={(event) => {
            onShow(showNames.find(({ value }) => value === event.target.value)?.value ?? 'all');
          }}
        />
      )}
      {shown.length === 0 ? (
        <p className="rounded-lg bg-bg px-6 py-5 text-sm text-muted shadow-cell">No student matches.</p>
      ) : (
        <ul
          aria-label="Latest submission per student"
          className="flex max-h-80 flex-col gap-1 overflow-y-auto rounded-lg bg-bg p-2 shadow-cell lg:max-h-[calc(100vh-15rem)]"
        >
          {shown.map((row) => (
            <li key={row.id}>
              <Student
                row={row}
                selected={row.id === selected}
                onSelect={() => {
                  onSelect(row.id);
                }}
              />
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
