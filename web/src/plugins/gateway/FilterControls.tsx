import { Select, TextInput, type SelectOption } from '../../ui/Field';

interface FilterSelectProps {
  label: string;
  value: string;
  options: readonly SelectOption[];
  onChange: (value: string) => void;
}

export function FilterSelect({ label, value, options, onChange }: FilterSelectProps) {
  return (
    <div className="min-w-0 flex-1 basis-36 sm:max-w-48">
      <Select
        aria-label={label}
        value={value}
        options={options}
        onChange={(event) => {
          onChange(event.target.value);
        }}
      />
    </div>
  );
}

interface FilterDateProps {
  label: string;
  value: string;
  min?: string;
  max?: string;
  onChange: (value: string) => void;
}

export function FilterDate({ label, onChange, ...limits }: FilterDateProps) {
  return (
    <label className="flex min-w-0 flex-1 basis-44 items-center gap-2 text-sm text-muted sm:max-w-56">
      {label}
      <TextInput
        {...limits}
        type="date"
        onChange={(event) => {
          onChange(event.target.value);
        }}
      />
    </label>
  );
}
