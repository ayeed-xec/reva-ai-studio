import { Fragment, type ReactNode } from 'react';

export interface Column<Row> {
  header: string;
  cell: (row: Row) => ReactNode;
  numeric?: boolean;
}

interface TableProps<Row> {
  caption: string;
  columns: readonly Column<Row>[];
  rows: readonly Row[];
  rowKey: (row: Row) => string;
  detail?: (row: Row) => ReactNode;
}

const cellPadding = 'px-3 py-2';

function alignment(numeric: boolean | undefined) {
  return numeric === true ? 'text-right font-mono tabular-nums' : 'text-left';
}

export function Table<Row>({ caption, columns, rows, rowKey, detail }: TableProps<Row>) {
  return (
    <div className="overflow-x-auto rounded-box border border-line bg-bg">
      <table className="w-full border-collapse text-sm">
        <caption className="sr-only">{caption}</caption>
        <thead>
          <tr>
            {columns.map((column) => (
              <th
                key={column.header}
                scope="col"
                className={`${cellPadding} ${alignment(column.numeric)} whitespace-nowrap border-b border-line bg-side text-xs font-semibold text-muted`}
              >
                {column.header}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {rows.map((row) => {
            const more = detail?.(row);
            const split = more !== undefined && more !== null;
            return (
              <Fragment key={rowKey(row)}>
                <tr className={`${split ? '' : 'border-b border-line last:border-b-0'} hover:bg-hover`}>
                  {columns.map((column) => (
                    <td key={column.header} className={`${cellPadding} ${alignment(column.numeric)} align-middle`}>
                      {column.cell(row)}
                    </td>
                  ))}
                </tr>
                {split ? (
                  <tr className="border-b border-line last:border-b-0">
                    <td colSpan={columns.length} className="px-3 pb-2 text-xs text-muted">
                      {more}
                    </td>
                  </tr>
                ) : null}
              </Fragment>
            );
          })}
        </tbody>
      </table>
    </div>
  );
}
