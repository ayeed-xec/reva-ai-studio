import { render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { describe, expect, it, vi } from "vitest";
import { Button } from "./Button";
import { ConfirmDialog, Dialog, ReasonDialog } from "./Dialog";

function Opener() {
  const [open, setOpen] = useState(false);
  return (
    <>
      <Button
        onClick={() => {
          setOpen(true);
        }}
      >
        Open
      </Button>
      {open ? (
        <Dialog
          title="Rename"
          description="Pick a new name."
          onClose={() => {
            setOpen(false);
          }}
        >
          <Button>First</Button>
          <Button>Last</Button>
        </Dialog>
      ) : null}
    </>
  );
}

describe("Dialog", () => {
  it("keeps_focus_inside_and_returns_it_to_the_opener_on_escape", async () => {
    const user = userEvent.setup();
    render(<Opener />);
    const opener = screen.getByRole("button", { name: "Open" });
    await user.click(opener);
    const dialog = screen.getByRole("dialog", { name: "Rename" });
    expect(dialog).toHaveAccessibleDescription("Pick a new name.");
    expect(within(dialog).getByRole("button", { name: "First" })).toHaveFocus();
    await user.tab();
    expect(within(dialog).getByRole("button", { name: "Last" })).toHaveFocus();
    await user.tab();
    expect(within(dialog).getByRole("button", { name: "First" })).toHaveFocus();
    await user.tab({ shift: true });
    expect(within(dialog).getByRole("button", { name: "Last" })).toHaveFocus();
    await user.keyboard("{Escape}");
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(opener).toHaveFocus();
  });
});

describe("ConfirmDialog", () => {
  it("shows_a_busy_danger_button_that_cannot_be_pressed_twice", () => {
    render(
      <ConfirmDialog
        title="Delete it?"
        detail="Gone for good."
        confirm="Delete"
        danger
        busy
        onConfirm={vi.fn()}
        onClose={vi.fn()}
      />,
    );
    const button = screen.getByRole("button", { name: "Delete" });
    expect(button).toBeDisabled();
    expect(button).toHaveAttribute("aria-busy", "true");
    expect(button.className).toContain("bg-err");
  });
});

describe("ReasonDialog", () => {
  it("refuses_an_empty_required_reason_then_sends_the_trimmed_text", async () => {
    const user = userEvent.setup();
    const confirmed = vi.fn();
    render(
      <ReasonDialog
        title="Why?"
        label="Reason"
        confirm="Go ahead"
        onConfirm={confirmed}
        onClose={vi.fn()}
      />,
    );
    await user.click(screen.getByRole("button", { name: "Go ahead" }));
    expect(confirmed).not.toHaveBeenCalled();
    const field = screen.getByLabelText("Reason");
    expect(field).toHaveAttribute("aria-invalid", "true");
    expect(field).toHaveAccessibleDescription("Write a short reason first.");
    await user.type(field, "  Card replaced  ");
    expect(field).toHaveAttribute("aria-invalid", "false");
    await user.click(screen.getByRole("button", { name: "Go ahead" }));
    expect(confirmed).toHaveBeenCalledWith("Card replaced");
  });

  it("allows_an_empty_reason_when_it_is_optional", async () => {
    const user = userEvent.setup();
    const confirmed = vi.fn();
    render(
      <ReasonDialog
        title="Why?"
        label="Reason"
        confirm="Decline"
        required={false}
        onConfirm={confirmed}
        onClose={vi.fn()}
      />,
    );
    await user.click(screen.getByRole("button", { name: "Decline" }));
    expect(confirmed).toHaveBeenCalledWith("");
  });
});
