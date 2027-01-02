import { useId } from 'react';
import { size } from './api';

interface FilePickerProps {
  files: readonly File[];
  onChange: (files: File[]) => void;
  label?: string;
}

export function FilePicker({ files, onChange, label = 'Files' }: FilePickerProps) {
  const id = useId();
  const total = files.reduce((sum, file) => sum + file.size, 0);
  return (
    <div className="flex flex-col gap-2">
      <label htmlFor={id} className="text-sm font-medium text-ink">
        {label}
      </label>
      <input
        id={id}
        type="file"
        multiple
        aria-describedby={`${id}-hint`}
        className="w-full rounded-box bg-side p-2 text-sm text-muted file:mr-4 file:h-9 file:cursor-pointer file:rounded-pill file:border file:border-line-strong file:bg-bg file:px-4 file:text-sm file:font-medium file:text-ink"
        onChange={(event) => {
          onChange(Array.from(event.target.files ?? []));
        }}
      />
      <p id={`${id}-hint`} className="text-xs text-muted">
        {files.length === 0
          ? 'CSV, JSON Lines, Parquet, images or any other files.'
          : `${String(files.length)} ${files.length === 1 ? 'file' : 'files'}, ${size(total)} in all.`}
      </p>
    </div>
  );
}
