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
    <div className="flex flex-col gap-1">
      <label htmlFor={id} className="text-xs font-semibold text-ink">
        {label}
      </label>
      <input
        id={id}
        type="file"
        multiple
        aria-describedby={`${id}-hint`}
        className="text-sm"
        onChange={(event) => {
          onChange(Array.from(event.target.files ?? []));
        }}
      />
      <p id={`${id}-hint`} className="text-xs text-muted">
        {files.length === 0
          ? 'CSV, JSON Lines, Parquet, images or any other files. The first rows or images are shown as a preview.'
          : `${String(files.length)} ${files.length === 1 ? 'file' : 'files'}, ${size(total)} in all.`}
      </p>
    </div>
  );
}
