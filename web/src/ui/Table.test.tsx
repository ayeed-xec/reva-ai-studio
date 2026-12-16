import { render, screen, within } from "@testing-library/react";
import { describe, expect, it } from "vitest";
import { Table, type Column } from "./Table";

interface Row {
  id: string;
  name: string;
}

const column = (header: string): Column<Row> => ({
  header,
  cell: (row) => `${header} of ${row.name}`,
});
const rows: Row[] = [{ id: "1", name: "Asha" }];

describe("Table", () => {
  it("stacks_rows_with_their_column_names_on_small_screens_when_it_has_more_than_four_columns", () => {
    const { container } = render(
      <Table
        caption="Wide"
        rowKey={(row) => row.id}
        rows={rows}
        columns={["A", "B", "C", "D", "E"].map(column)}
      />,
    );

    expect(container.firstElementChild).toHaveAttribute(
      "data-stacked",
      "small-screens",
    );
    const cells = within(
      screen.getByRole("table", { name: "Wide" }),
    ).getAllByRole("cell");
    expect(cells.map((cell) => cell.getAttribute("data-label"))).toEqual([
      "A",
      "B",
      "C",
      "D",
      "E",
    ]);
  });

  it("keeps_a_narrow_table_as_a_table", () => {
    const { container } = render(
      <Table
        caption="Narrow"
        rowKey={(row) => row.id}
        rows={rows}
        columns={["A", "B", "C", "D"].map(column)}
      />,
    );

    expect(container.firstElementChild).not.toHaveAttribute("data-stacked");
    expect(
      within(screen.getByRole("table", { name: "Narrow" })).getAllByRole(
        "cell",
      )[0],
    ).not.toHaveAttribute("data-label");
  });
});
