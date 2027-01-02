import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { Table } from '../../ui/Table';
import { imageUrl, previewQuery, size } from './api';

interface PreviewProps {
  id: string;
  version: number;
}

export function Preview({ id, version }: PreviewProps) {
  const preview = useQuery(previewQuery(id, version));
  return (
    <QueryStatus query={preview} loading="Reading the first rows" failure="The preview could not be read">
      {(shown) => (
        <div className="flex flex-col gap-4 pb-4">
          {shown.table === null ? null : (
            <div className="flex flex-col gap-1">
              <p className="px-6 text-sm text-muted">First rows of {shown.table.file}</p>
              <Table
                caption={`First rows of ${shown.table.file}`}
                rows={shown.table.rows.map((cells, index) => ({ index, cells }))}
                rowKey={(row) => String(row.index)}
                columns={shown.table.columns.map((column, position) => ({
                  header: column,
                  cell: (row: { cells: string[] }) => row.cells[position] ?? '',
                }))}
              />
            </div>
          )}
          {shown.images.length === 0 ? null : (
            <ul aria-label="First images" className="flex flex-wrap gap-3 px-6">
              {shown.images.map((name) => (
                <li key={name} className="flex w-32 flex-col gap-1 text-xs text-muted">
                  <img
                    src={imageUrl(id, version, name)}
                    alt={name}
                    className="h-24 w-32 rounded-box bg-side object-cover"
                  />
                  <span className="truncate">{name}</span>
                </li>
              ))}
            </ul>
          )}
          {shown.note === null ? null : <p className="px-6 text-sm text-muted">{shown.note}</p>}
          <details className="px-6">
            <summary className="cursor-pointer text-sm font-medium">
              {String(shown.file_count)} {shown.file_count === 1 ? 'file' : 'files'}
            </summary>
            <ul className="mt-2 flex flex-col gap-0.5 font-mono text-xs">
              {shown.files.map((file) => (
                <li key={file.name}>
                  {file.name} ({size(file.bytes)})
                </li>
              ))}
            </ul>
          </details>
        </div>
      )}
    </QueryStatus>
  );
}
