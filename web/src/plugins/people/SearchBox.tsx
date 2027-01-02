import { Icon } from '../../ui/Icon';

interface SearchBoxProps {
  label: string;
  value: string;
  onChange: (value: string) => void;
}

export function SearchBox({ label, value, onChange }: SearchBoxProps) {
  return (
    <label className="flex h-11 w-full items-center gap-3 rounded-pill bg-side px-4 text-muted focus-within:bg-bg focus-within:shadow-cell-active sm:w-72">
      <Icon name="search" size={16} />
      <span className="sr-only">{label}</span>
      <input
        type="search"
        value={value}
        placeholder="Search"
        onChange={(event) => {
          onChange(event.target.value);
        }}
        className="w-full border-0 bg-transparent text-base text-ink focus-visible:shadow-none"
      />
    </label>
  );
}
