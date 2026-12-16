import {
  useId,
  type InputHTMLAttributes,
  type ReactNode,
  type SelectHTMLAttributes,
  type TextareaHTMLAttributes,
} from "react";

export interface ControlProps {
  id: string;
  "aria-describedby": string | undefined;
  "aria-invalid": boolean;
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
  const describedBy = [
    hint === undefined ? null : hintId,
    error === undefined ? null : errorId,
  ]
    .filter((part) => part !== null)
    .join(" ");
  return (
    <div className="flex flex-col gap-1">
      <label htmlFor={id} className="text-xs font-semibold text-ink">
        {label}
      </label>
      {children({
        id,
        "aria-describedby": describedBy === "" ? undefined : describedBy,
        "aria-invalid": error !== undefined,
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
  "w-full rounded-box border border-line-strong bg-bg text-sm text-text shadow-card hover:border-muted/50 disabled:cursor-not-allowed disabled:bg-side disabled:text-muted aria-invalid:border-err aria-invalid:focus-visible:border-err";

export const controlShape = `h-8.5 px-2.5 ${controlBase}`;

type TextInputProps = Omit<
  InputHTMLAttributes<HTMLInputElement>,
  "className" | "style"
>;

export function TextInput(props: TextInputProps) {
  return <input className={controlShape} {...props} />;
}

type TextAreaProps = Omit<
  TextareaHTMLAttributes<HTMLTextAreaElement>,
  "className" | "style"
>;

export function TextArea(props: TextAreaProps) {
  return (
    <textarea className={`min-h-20 px-2.5 py-2 ${controlBase}`} {...props} />
  );
}

export interface SelectOption {
  value: string;
  label: string;
}

interface SelectProps extends Omit<
  SelectHTMLAttributes<HTMLSelectElement>,
  "className" | "style" | "children"
> {
  options: readonly SelectOption[];
}

export function Select({ options, ...props }: SelectProps) {
  return (
    <select className={controlShape} {...props}>
      {options.map((option) => (
        <option key={option.value} value={option.value}>
          {option.label}
        </option>
      ))}
    </select>
  );
}
