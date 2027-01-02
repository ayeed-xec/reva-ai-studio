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

const cellPadding = 'px-3 py-3.5 first:pl-6 last:pr-6 max-sm:px-2 max-sm:first:min-w-24';
const stackAfter = 4;
const stackedRow = 'max-sm:block max-sm:py-1';
const stackedCell =
  'max-sm:flex max-sm:items-start max-sm:justify-between max-sm:gap-3 max-sm:px-6 max-sm:py-1 max-sm:text-right max-sm:before:shrink-0 max-sm:before:text-left max-sm:before:font-sans max-sm:before:text-xs max-sm:before:font-semibold max-sm:before:text-muted max-sm:before:content-[attr(data-label)]';

function alignment(numeric: boolean | undefined) {
  return numeric === true ? 'text-right font-mono tabular-nums' : 'text-left';
}

export function Table<Row>({ caption, columns, rows, rowKey, detail }: TableProps<Row>) {
  const stacked = columns.length > stackAfter;
  return (
    <div
      className="overflow-x-auto rounded-lg bg-bg shadow-cell in-data-panel:rounded-none in-data-panel:shadow-none"
      data-stacked={stacked ? 'small-screens' : undefined}
    >
      <table className={`w-full border-collapse text-sm ${stacked ? 'max-sm:block' : ''}`}>
        <caption className="sr-only">{caption}</caption>
        <thead className={stacked ? 'max-sm:sr-only' : undefined}>
          <tr>
            {columns.map((column) => (
              <th
                key={column.header}
                scope="col"
                className={`${cellPadding} ${column.numeric === true ? 'text-right' : 'text-left'} whitespace-nowrap pt-4 pb-2 text-sm font-normal text-muted`}
              >
                {column.header}
              </th>
            ))}
          </tr>
        </thead>
        <tbody className={stacked ? 'max-sm:block' : undefined}>
          {rows.map((row) => {
            const more = detail?.(row);
            const split = more !== undefined && more !== null;
            return (
              <Fragment key={rowKey(row)}>
                <tr
                  className={`border-t border-line/70 hover:bg-side ${stacked ? stackedRow : ''}`}
                >
                  {columns.map((column) => (
                    <td
                      key={column.header}
                      data-label={stacked ? column.header : undefined}
                      className={`${cellPadding} ${alignment(column.numeric)} align-middle ${stacked ? stackedCell : ''}`}
                    >
                      {column.cell(row)}
                    </td>
                  ))}
                </tr>
                {split ? (
                  <tr className={stacked ? stackedRow : undefined}>
                    <td
                      colSpan={columns.length}
                      className={`px-6 pb-3 text-sm text-muted ${stacked ? 'max-sm:block' : ''}`}
                    >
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
