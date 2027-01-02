import type { InputHTMLAttributes } from 'react';

type FileInputProps = Omit<InputHTMLAttributes<HTMLInputElement>, 'type' | 'className' | 'style'>;

export function FileInput(props: FileInputProps) {
  return (
    <input
      type="file"
      className="w-full min-w-0 cursor-pointer rounded-box bg-side p-1.5 text-sm text-muted hover:bg-hover file:mr-3 file:h-8 file:cursor-pointer file:rounded-pill file:border-0 file:bg-bg file:px-4 file:text-sm file:font-medium file:text-ink disabled:cursor-not-allowed"
      {...props}
    />
  );
}
