import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { describe, expect, it, vi } from "vitest";
import { toastLifetimeMs, Toaster } from "./Toaster";
import { useToasts } from "./toasts";

describe("Toaster", () => {
  it("announces_a_toast_and_dismisses_it_on_request", async () => {
    const user = userEvent.setup();
    render(<Toaster />);

    act(() => {
      useToasts.getState().show("Booked S3, Thursday 14:00 to 16:00", "ok");
    });
    const notifications = screen.getByRole("status");
    expect(notifications).toHaveTextContent(
      "Booked S3, Thursday 14:00 to 16:00",
    );

    await user.click(
      within(notifications).getByRole("button", {
        name: "Dismiss notification",
      }),
    );
    expect(notifications).toBeEmptyDOMElement();
  });

  it("removes_a_toast_after_its_lifetime", () => {
    vi.useFakeTimers();
    render(<Toaster />);

    act(() => {
      useToasts
        .getState()
        .show("Request sent to Dr. Priya Nair for endorsement", "info");
    });
    act(() => {
      vi.advanceTimersByTime(toastLifetimeMs);
    });

    expect(screen.getByRole("status")).toBeEmptyDOMElement();
    vi.useRealTimers();
  });
});
