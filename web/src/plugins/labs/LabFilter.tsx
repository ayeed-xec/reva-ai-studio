import type { ReactNode } from 'react';
import { subjects, topicOf } from '../../shell/programme';
import { Icon } from '../../ui/Icon';
import { Segmented } from '../../ui/Segmented';
import type { SubjectChoice } from './labFilters';

interface SearchInputProps {
  label: string;
  value: string;
  onChange: (value: string) => void;
  children?: ReactNode;
}

export function SearchInput({ label, value, onChange, children }: SearchInputProps) {
  return (
    <div className="flex h-11 w-full min-w-0 items-center gap-3 rounded-pill bg-side px-4 text-muted focus-within:bg-bg focus-within:shadow-cell-active">
      {children ?? <Icon name="search" size={16} />}
      <input
        type="search"
        aria-label={label}
        value={value}
        placeholder="Search"
        onChange={(event) => {
          onChange(event.target.value);
        }}
        className="w-full min-w-0 border-0 bg-transparent text-base text-ink focus-visible:shadow-none"
      />
    </div>
  );
}

interface LabFilterProps {
  codes: readonly string[];
  subject: SubjectChoice;
  onSubject: (subject: SubjectChoice) => void;
  search: ReactNode;
}

export function LabFilter({ codes, subject, onSubject, search }: LabFilterProps) {
  const present = subjects.filter(
    ({ value }) => value === subject || codes.some((code) => topicOf(code)?.subject === value),
  );
  return (
    <div className="flex flex-wrap items-center justify-between gap-4">
      {present.length < 2 && subject === 'all' ? null : (
        <div className="max-w-full min-w-0 overflow-x-auto whitespace-nowrap">
          <div className="w-max">
            <Segmented
              label="Subject"
              options={[{ value: 'all', label: 'All' }, ...present]}
              value={subject}
              onChange={onSubject}
            />
          </div>
        </div>
      )}
      <div className="w-full sm:w-64">{search}</div>
    </div>
  );
}
