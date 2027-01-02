import { screen, waitFor } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { describe, expect, it } from "vitest";
import type { ShellNav } from "../../api/client";
import { serveApi } from "../../mocks/handlers";
import { server } from "../../mocks/server";
import { renderStudio } from "../../test/renderStudio";
import { plugins } from "..";
import type { NotificationInbox } from "./api";

const nav: ShellNav = {
  person: { display_name: "Fixture Student", roles: ["Student"] },
  sections: [
    {
      title: "Account",
      entries: [
        { plugin: "notifications", path: "/messages", label: "Messages" },
      ],
    },
  ],
};

const id = "0190c4a2-5555-7000-8000-0000000000aa";

const inbox: NotificationInbox = {
  messages: [
    {
      id,
      topic: "decisions.reservation_approved",
      subject: "Approved: GPU reservation for Monday 10:00",
      body: "GPU reservation for Monday 10:00 is approved.\n\nArrive five minutes early.",
      reason: "no delivery route is configured",
      created_at: "2026-12-07T04:30:00Z",
      read_at: null,
    },
  ],
  unread: 1,
  email_ready: false,
};

describe("in-app messages", () => {
  it("lists messages that could not be emailed and says why", async () => {
    server.use(serveApi("/api/notifications/inbox", inbox));
    renderStudio({ plugins, nav, path: "/messages" });

    expect(
      await screen.findByText("Approved: GPU reservation for Monday 10:00"),
    ).toBeInTheDocument();
    expect(screen.getByText(/Arrive five minutes early/)).toBeInTheDocument();
    expect(
      screen.getByText(/Email is not set up on this server/),
    ).toBeInTheDocument();
    expect(screen.getByText("1 unread")).toBeInTheDocument();
  });

  it("marks a message as read", async () => {
    let marked = "";
    server.use(
      serveApi("/api/notifications/inbox", inbox),
      http.post("*/api/notifications/inbox/:id/read", ({ params }) => {
        marked = String(params.id);
        return new HttpResponse(null, { status: 204 });
      }),
    );
    const { user } = renderStudio({ plugins, nav, path: "/messages" });

    await user.click(
      await screen.findByRole("button", { name: "Mark as read" }),
    );

    expect(marked).toBe(id);
  });

  it("marks every unread message and opens the page a message is about", async () => {
    const marked: string[] = [];
    const [first] = inbox.messages;
    server.use(
      serveApi("/api/notifications/inbox", {
        ...inbox,
        messages: [
          { ...first, id: "0190c4a2-5555-7000-8000-0000000000ab", topic: "teaching.new_lab" },
          { ...first, id },
        ],
        unread: 2,
      }),
      http.post("*/api/notifications/inbox/:id/read", ({ params }) => {
        marked.push(String(params.id));
        return new HttpResponse(null, { status: 204 });
      }),
    );
    const { user } = renderStudio({
      plugins,
      nav: {
        ...nav,
        sections: [...nav.sections, { title: "Learn", entries: [{ plugin: "labs", path: "/labs", label: "My labs" }] }],
      },
      path: "/messages",
    });

    expect(await screen.findByRole("link", { name: "Open my labs" })).toHaveAttribute("href", "/labs");
    await user.click(screen.getByRole("button", { name: "Mark all as read" }));
    await waitFor(() => {
      expect(marked).toHaveLength(2);
    });
  });

  it("says when there are no messages", async () => {
    server.use(
      serveApi("/api/notifications/inbox", {
        messages: [],
        unread: 0,
        email_ready: true,
      }),
    );
    renderStudio({ plugins, nav, path: "/messages" });

    expect(await screen.findByText("No messages")).toBeInTheDocument();
    expect(screen.queryByText(/Email is not set up/)).toBeNull();
  });
});
