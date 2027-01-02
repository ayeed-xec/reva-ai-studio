import { Icon } from '../../ui/Icon';

interface SearchFieldProps {
  label: string;
  value: string;
  placeholder?: string;
  onChange: (value: string) => void;
}

export function SearchField({ label, value, placeholder = 'Search', onChange }: SearchFieldProps) {
  return (
    <label className="flex h-11 w-full items-center gap-3 rounded-pill bg-side px-4 text-muted focus-within:bg-bg focus-within:shadow-cell-active">
      <Icon name="search" size={16} />
      <span className="sr-only">{label}</span>
      <input
        type="search"
        value={value}
        placeholder={placeholder}
        onChange={(event) => {
          onChange(event.target.value);
        }}
        className="w-full min-w-0 border-0 bg-transparent text-base text-ink focus-visible:shadow-none"
      />
    </label>
  );
}
