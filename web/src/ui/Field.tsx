import {
  useId,
  type InputHTMLAttributes,
  type ReactNode,
  type SelectHTMLAttributes,
  type TextareaHTMLAttributes,
} from 'react';
import { Icon } from './Icon';

export interface ControlProps {
  id: string;
  'aria-describedby': string | undefined;
  'aria-invalid': boolean;
}

interface FieldProps {
  label: string;
  hint?: string;
  error?: string | undefined;
  children: (control: ControlProps) => ReactNode;
}

export function Field({ label, hint, error, children }: FieldProps) {
  const id = useId();
  const hintId = `${id}-hint`;
  const errorId = `${id}-error`;
  const describedBy = [hint === undefined ? null : hintId, error === undefined ? null : errorId]
    .filter((part) => part !== null)
    .join(' ');
  return (
    <div className="flex flex-col gap-2">
      <label htmlFor={id} className="text-sm font-medium text-ink">
        {label}
      </label>
      {children({
        id,
        'aria-describedby': describedBy === '' ? undefined : describedBy,
        'aria-invalid': error !== undefined,
      })}
      {hint === undefined ? null : (
        <p id={hintId} className="text-xs text-muted">
          {hint}
        </p>
      )}
      {error === undefined ? null : (
        <p id={errorId} className="text-xs font-medium text-err">
          {error}
        </p>
      )}
    </div>
  );
}

const controlBase =
  'w-full rounded-box border border-transparent bg-side text-base text-ink hover:bg-hover focus-visible:bg-bg disabled:cursor-not-allowed disabled:text-muted disabled:hover:bg-side aria-invalid:border-err aria-invalid:focus-visible:border-err';

export const controlShape = `h-11 px-4 ${controlBase}`;

type TextInputProps = Omit<InputHTMLAttributes<HTMLInputElement>, 'className' | 'style'>;

export function TextInput(props: TextInputProps) {
  return <input className={controlShape} {...props} />;
}

type TextAreaProps = Omit<TextareaHTMLAttributes<HTMLTextAreaElement>, 'className' | 'style'>;

export function TextArea(props: TextAreaProps) {
  return <textarea className={`min-h-28 px-4 py-3 ${controlBase}`} {...props} />;
}

export interface SelectOption {
  value: string;
  label: string;
}

interface SelectProps extends Omit<SelectHTMLAttributes<HTMLSelectElement>, 'className' | 'style' | 'children'> {
  options: readonly SelectOption[];
}

export function Select({ options, ...props }: SelectProps) {
  return (
    <span className="relative block">
      <select className={`${controlShape} cursor-pointer appearance-none pr-10`} {...props}>
        {options.map((option) => (
          <option key={option.value} value={option.value}>
            {option.label}
          </option>
        ))}
      </select>
      <span className="pointer-events-none absolute inset-y-0 right-4 flex items-center text-muted">
        <Icon name="down" size={14} />
      </span>
    </span>
  );
}
