import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { Button } from "./Button";
import { Field, Select, TextInput } from "./Field";
import { Kpi, KpiRow } from "./Kpi";
import { PageHead } from "./PageHead";
import { Panel } from "./Panel";
import { Pill } from "./Pill";
import { Table } from "./Table";
import { DeniedState, EmptyState } from "./states";

interface Slice {
  id: string;
  node: string;
  memoryGb: number;
}

const slices: Slice[] = [
  { id: "S1", node: "student-gpu-1", memoryGb: 24 },
  { id: "R1", node: "researcher-gpu-0", memoryGb: 48 },
];

describe("ui kit", () => {
  it("table_has_a_caption_and_column_headers", () => {
    render(
      <Table
        caption="GPU slices"
        rows={slices}
        rowKey={(slice) => slice.id}
        columns={[
          { header: "Slice", cell: (slice) => slice.id },
          { header: "Node", cell: (slice) => slice.node },
          {
            header: "Memory (GB)",
            cell: (slice) => slice.memoryGb,
            numeric: true,
          },
        ]}
      />,
    );

    const table = screen.getByRole("table", { name: "GPU slices" });
    expect(
      within(table)
        .getAllByRole("columnheader")
        .map((header) => header.textContent),
    ).toEqual(["Slice", "Node", "Memory (GB)"]);
    expect(
      within(table).getByRole("row", { name: "R1 researcher-gpu-0 48" }),
    ).toBeInTheDocument();
  });

  it("field_labels_its_control_and_describes_it_with_hint_and_error", () => {
    render(
      <Field
        label="Hours requested"
        hint="Up to 20 hours a week"
        error="Enter a whole number of hours"
      >
        {(control) => <TextInput {...control} inputMode="numeric" />}
      </Field>,
    );

    const input = screen.getByRole("textbox", { name: "Hours requested" });
    expect(input).toHaveAccessibleDescription(
      "Up to 20 hours a week Enter a whole number of hours",
    );
    expect(input).toBeInvalid();
  });

  it("select_offers_its_options_under_the_field_label", async () => {
    const user = userEvent.setup();
    render(
      <Field label="Slice size">
        {(control) => (
          <Select
            {...control}
            defaultValue="24"
            options={[
              { value: "24", label: "24 GB" },
              { value: "48", label: "48 GB" },
            ]}
          />
        )}
      </Field>,
    );

    const select = screen.getByRole("combobox", { name: "Slice size" });
    await user.selectOptions(select, "48 GB");
    expect(select).toHaveValue("48");
  });

  it("kpi_pairs_each_figure_with_its_label_and_meter", () => {
    render(
      <KpiRow>
        <Kpi
          label="Labs completed"
          value="12 / 22"
          progress={{ value: 12, max: 22 }}
          detail="55% complete"
        />
      </KpiRow>,
    );

    expect(screen.getByRole("term")).toHaveTextContent("Labs completed");
    expect(screen.getAllByRole("definition")[0]).toHaveTextContent("12 / 22");
    expect(
      screen.getByRole("meter", { name: "Labs completed" }),
    ).toHaveAttribute("value", "12");
  });

  it("panel_is_a_region_named_by_its_title", () => {
    render(
      <Panel
        title="Sharing policy"
        actions={<Button>Open GPU allocation</Button>}
      >
        Idle sessions stop after 20 minutes.
      </Panel>,
    );

    const panel = screen.getByRole("region", { name: "Sharing policy" });
    expect(
      within(panel).getByRole("button", { name: "Open GPU allocation" }),
    ).toBeInTheDocument();
  });

  it("pill_states_its_status_in_words", () => {
    render(<Pill tone="warn">Pending approval</Pill>);

    expect(screen.getByText("Pending approval")).toBeVisible();
  });

  it("page_head_gives_the_page_its_heading", () => {
    render(
      <PageHead
        title="Compute"
        subtitle="Four GPUs across two nodes"
        actions={<Button>Export</Button>}
      />,
    );

    expect(
      screen.getByRole("heading", { level: 1, name: "Compute" }),
    ).toBeInTheDocument();
    expect(screen.getByText("Four GPUs across two nodes")).toBeInTheDocument();
  });

  it("button_submits_only_when_asked", () => {
    render(
      <>
        <Button>Cancel</Button>
        <Button variant="primary" type="submit">
          Book slot
        </Button>
      </>,
    );

    expect(screen.getByRole("button", { name: "Cancel" })).toHaveAttribute(
      "type",
      "button",
    );
    expect(screen.getByRole("button", { name: "Book slot" })).toHaveAttribute(
      "type",
      "submit",
    );
  });

  it("empty_and_denied_states_say_what_happened_and_what_to_do", () => {
    render(
      <>
        <EmptyState
          title="No bookings yet"
          detail="Book a GPU slice to see it here."
        />
        <DeniedState detail="Ask the AI Lab administrators for access." />
      </>,
    );

    expect(
      screen.getByRole("heading", { name: "No bookings yet" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("heading", {
        name: "You do not have access to this page",
      }),
    ).toBeInTheDocument();
    expect(
      screen.getByText("Ask the AI Lab administrators for access."),
    ).toBeInTheDocument();
  });
});
