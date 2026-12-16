import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { Button } from '../../ui/Button';
import { ErrorState, LoadingState } from '../../ui/states';
import { useToasts } from '../../ui/toasts';
import { datasetFilesQuery, previewCsv, type DatasetFile } from './api';

function sizeText(size: number | null): string {
  if (size === null) {
    return '';
  }
  if (size < 1024 * 1024) {
    return `${String(Math.max(1, Math.round(size / 1024)))} KB`;
  }
  return `${(size / (1024 * 1024)).toFixed(1)} MB`;
}

export function DatasetsPanel({ lab }: { lab: string }) {
  const files = useQuery(datasetFilesQuery(lab));
  if (files.isPending) {
    return <LoadingState label="Looking for your datasets…" />;
  }
  if (files.isError) {
    return (
      <ErrorState
        title="Your datasets could not be listed"
        detail="Check your network connection, then try again."
        onRetry={() => {
          void files.refetch();
        }}
      />
    );
  }
  if (files.data.length === 0) {
    return (
      <p className="text-sm text-muted">
        This lab has no datasets. Datasets you add from the Datasets page appear here, under datasets/.
      </p>
    );
  }
  return (
    <ul className="m-0 flex list-none flex-col gap-2 p-0">
      {files.data.map((file) => (
        <DatasetRow key={file.path} lab={lab} file={file} />
      ))}
    </ul>
  );
}

function DatasetRow({ lab, file }: { lab: string; file: DatasetFile }) {
  const show = useToasts((state) => state.show);
  const [rows, setRows] = useState<string[][] | null>(null);
  const [failed, setFailed] = useState(false);
  const isCsv = file.path.toLowerCase().endsWith('.csv');
  const copy = () => {
    navigator.clipboard.writeText(file.path).then(
      () => {
        show(`Copied ${file.path}`, 'ok');
      },
      () => {
        show('The path could not be copied. Select it and copy it yourself.', 'err');
      },
    );
  };
  const preview = () => {
    if (rows !== null) {
      setRows(null);
      return;
    }
    setFailed(false);
    previewCsv(lab, file.path).then(setRows, () => {
      setFailed(true);
    });
  };
  return (
    <li className="flex flex-col gap-2 rounded-box border border-line bg-bg p-2">
      <div className="flex items-start justify-between gap-2">
        <span className="min-w-0 flex-1">
          <code className="block break-all font-mono text-xs text-ink">{file.path}</code>
          <span className="text-xs text-muted">{sizeText(file.size)}</span>
        </span>
        <span className="flex shrink-0 gap-1">
          <Button onClick={copy} aria-label={`Copy the path ${file.path}`}>
            Copy path
          </Button>
          {isCsv ? (
            <Button onClick={preview} aria-expanded={rows !== null} aria-label={`Preview ${file.path}`}>
              {rows === null ? 'Preview' : 'Hide'}
            </Button>
          ) : null}
        </span>
      </div>
      {failed ? <p className="text-xs text-err">The preview could not be loaded.</p> : null}
      {rows === null ? null : <Preview rows={rows} name={file.path} />}
    </li>
  );
}

function Preview({ rows, name }: { rows: string[][]; name: string }) {
  const [head, ...body] = rows;
  if (head === undefined) {
    return <p className="text-xs text-muted">The file is empty.</p>;
  }
  return (
    <div className="overflow-x-auto rounded-box border border-line">
      <table className="w-full border-collapse font-mono text-xs">
        <caption className="sr-only">First rows of {name}</caption>
        <thead className="bg-side">
          <tr>
            {head.map((cell, index) => (
              <th key={`${String(index)}-${cell}`} scope="col" className="whitespace-nowrap px-2 py-1 text-left font-semibold text-ink">
                {cell}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {body.map((row, rowIndex) => (
            <tr key={String(rowIndex)} className="border-t border-line">
              {row.map((cell, index) => (
                <td key={`${String(index)}-${cell}`} className="whitespace-nowrap px-2 py-1 text-text">
                  {cell}
                </td>
              ))}
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}
