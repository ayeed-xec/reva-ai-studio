import type { ReactNode } from "react";
import { Button } from "../../ui/Button";
import { Panel } from "../../ui/Panel";
import { Table } from "../../ui/Table";
import { EmptyState } from "../../ui/states";

export interface InsightColumn<Row> {
  header: string;
  value: (row: Row) => string | number | null;
  numeric?: boolean;
  show?: (row: Row) => ReactNode;
}

function quoted(value: string | number | null): string {
  const text = value === null ? "" : String(value);
  return /[",\n\r]/.test(text) ? `"${text.replaceAll('"', '""')}"` : text;
}

export function toCsv<Row>(
  columns: readonly InsightColumn<Row>[],
  rows: readonly Row[],
): string {
  return [
    columns.map((column) => quoted(column.header)).join(","),
    ...rows.map((row) =>
      columns.map((column) => quoted(column.value(row))).join(","),
    ),
  ]
    .map((line) => `${line}\n`)
    .join("");
}

function saveCsv(document: string, name: string) {
  const address = URL.createObjectURL(
    new Blob([document], { type: "text/csv" }),
  );
  const link = window.document.createElement("a");
  link.href = address;
  link.download = name;
  link.click();
  URL.revokeObjectURL(address);
}

interface InsightTableProps<Row> {
  title: string;
  file: string;
  columns: readonly InsightColumn<Row>[];
  rows: readonly Row[];
  rowKey: (row: Row) => string;
  empty: string;
}

export function InsightTable<Row>({
  title,
  file,
  columns,
  rows,
  rowKey,
  empty,
}: InsightTableProps<Row>) {
  return (
    <Panel
      title={title}
      flush
      actions={
        <Button
          disabled={rows.length === 0}
          onClick={() => {
            saveCsv(toCsv(columns, rows), `${file}.csv`);
          }}
        >
          Export CSV
        </Button>
      }
    >
      {rows.length === 0 ? (
        <EmptyState
          title={empty}
          detail="Try a longer period or fewer filters."
        />
      ) : (
        <Table
          caption={title}
          rows={rows}
          rowKey={rowKey}
          columns={columns.map((column) => ({
            header: column.header,
            numeric: column.numeric === true,
            cell: (row: Row) => column.show?.(row) ?? column.value(row) ?? "—",
          }))}
        />
      )}
    </Panel>
  );
}
