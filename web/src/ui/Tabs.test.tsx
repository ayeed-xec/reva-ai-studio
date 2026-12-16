import { render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it } from "vitest";
import { Tabs } from "./Tabs";

function renderTabs() {
  render(
    <Tabs
      label="Lab views"
      tabs={[
        { id: "tasks", label: "Tasks", panel: "Four tasks" },
        { id: "results", label: "Results", panel: "Score 92%" },
        { id: "notes", label: "Notes", panel: "Faculty notes" },
      ]}
    />,
  );
  return userEvent.setup();
}

describe("Tabs", () => {
  it("only_the_selected_tab_is_in_the_tab_order", async () => {
    const user = renderTabs();

    await user.tab();

    expect(screen.getByRole("tab", { name: "Tasks" })).toHaveFocus();
    expect(screen.getByRole("tabpanel", { name: "Tasks" })).toHaveTextContent(
      "Four tasks",
    );
  });

  it("arrow_keys_move_between_tabs_and_wrap", async () => {
    const user = renderTabs();
    await user.tab();

    await user.keyboard("{ArrowRight}");
    expect(screen.getByRole("tab", { name: "Results" })).toHaveFocus();
    expect(screen.getByRole("tab", { name: "Results" })).toHaveAttribute(
      "aria-selected",
      "true",
    );
    expect(screen.getByRole("tabpanel", { name: "Results" })).toHaveTextContent(
      "Score 92%",
    );

    await user.keyboard("{ArrowLeft}{ArrowLeft}");
    expect(screen.getByRole("tab", { name: "Notes" })).toHaveFocus();
  });

  it("home_and_end_jump_to_first_and_last_tab", async () => {
    const user = renderTabs();
    await user.tab();

    await user.keyboard("{End}");
    expect(screen.getByRole("tab", { name: "Notes" })).toHaveFocus();

    await user.keyboard("{Home}");
    expect(screen.getByRole("tab", { name: "Tasks" })).toHaveFocus();
  });
});
