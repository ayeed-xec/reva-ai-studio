import { Fragment, type ReactNode } from "react";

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

const cellPadding = "px-3 py-2";
const stackAfter = 4;
const stackedRow = "max-sm:block max-sm:py-1";
const stackedCell =
  "max-sm:flex max-sm:items-start max-sm:justify-between max-sm:gap-3 max-sm:py-1 max-sm:text-right max-sm:before:shrink-0 max-sm:before:text-left max-sm:before:text-xs max-sm:before:font-semibold max-sm:before:text-muted max-sm:before:content-[attr(data-label)]";

function alignment(numeric: boolean | undefined) {
  return numeric === true ? "text-right font-mono tabular-nums" : "text-left";
}

export function Table<Row>({
  caption,
  columns,
  rows,
  rowKey,
  detail,
}: TableProps<Row>) {
  const stacked = columns.length > stackAfter;
  return (
    <div
      className="overflow-x-auto rounded-lg border border-line bg-bg shadow-card"
      data-stacked={stacked ? "small-screens" : undefined}
    >
      <table
        className={`w-full border-collapse text-sm ${stacked ? "max-sm:block" : ""}`}
      >
        <caption className="sr-only">{caption}</caption>
        <thead className={stacked ? "max-sm:sr-only" : undefined}>
          <tr>
            {columns.map((column) => (
              <th
                key={column.header}
                scope="col"
                className={`${cellPadding} ${alignment(column.numeric)} whitespace-nowrap border-b border-line bg-side text-xs font-semibold tracking-wide text-muted uppercase`}
              >
                {column.header}
              </th>
            ))}
          </tr>
        </thead>
        <tbody className={stacked ? "max-sm:block" : undefined}>
          {rows.map((row) => {
            const more = detail?.(row);
            const split = more !== undefined && more !== null;
            return (
              <Fragment key={rowKey(row)}>
                <tr
                  className={`${split ? "" : "border-b border-line last:border-b-0"} hover:bg-canvas ${stacked ? stackedRow : ""}`}
                >
                  {columns.map((column) => (
                    <td
                      key={column.header}
                      data-label={stacked ? column.header : undefined}
                      className={`${cellPadding} ${alignment(column.numeric)} align-middle ${stacked ? stackedCell : ""}`}
                    >
                      {column.cell(row)}
                    </td>
                  ))}
                </tr>
                {split ? (
                  <tr
                    className={`border-b border-line last:border-b-0 ${stacked ? stackedRow : ""}`}
                  >
                    <td
                      colSpan={columns.length}
                      className={`px-3 pb-2 text-xs text-muted ${stacked ? "max-sm:block" : ""}`}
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
