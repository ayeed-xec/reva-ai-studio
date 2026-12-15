import { fireEvent, screen, within } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { describe, expect, it } from "vitest";
import type { ShellNav } from "../../api/client";
import { failApi, holdApi, serveApi } from "../../mocks/handlers";
import { server } from "../../mocks/server";
import { renderStudio } from "../../test/renderStudio";
import { plugins } from "..";
import type {
  NotificationDelivery,
  NotificationPreferences,
  PreferencesChoice,
  TemplateDraft,
} from "./api";
import { browserOffsetMinutes, utcOffsetLabel } from "./clock";

const home = {
  title: null,
  entries: [{ plugin: "home", path: "/", label: "Home" }],
};
const account = {
  title: "Account",
  entries: [
    {
      plugin: "notifications",
      path: "/settings/notifications",
      label: "Notifications",
    },
  ],
};
const studentNav: ShellNav = {
  person: { display_name: "Aarav Sharma", roles: ["Student"] },
  sections: [home, account],
};
const adminNav: ShellNav = {
  person: { display_name: "Lakshmi Anand", roles: ["Admin"] },
  sections: [
    home,
    account,
    {
      title: "Administration",
      entries: [
        {
          plugin: "notifications",
          path: "/admin/notifications/templates",
          label: "Notification templates",
        },
        {
          plugin: "notifications",
          path: "/admin/notifications/deliveries",
          label: "Notification log",
        },
      ],
    },
  ],
};
const withoutNotifications: ShellNav = {
  person: studentNav.person,
  sections: [home],
};

const preferencesPath = "/api/notifications/preferences";
const quietAtNight: NotificationPreferences = {
  channel: "email",
  teams_channel: null,
  quiet_hours: { from_minute: 1320, until_minute: 420 },
  utc_offset_minutes: 330,
  teams_channels: ["gpu-operations"],
  email_ready: true,
};
const anyTime: NotificationPreferences = { ...quietAtNight, quiet_hours: null };

function acceptPreferences(received: PreferencesChoice[]) {
  return http.put(`*${preferencesPath}`, async ({ request }) => {
    const choice = (await request.json()) as PreferencesChoice;
    received.push(choice);
    return HttpResponse.json({
      ...choice,
      teams_channels: quietAtNight.teams_channels,
      email_ready: true,
    });
  });
}

function refuse(path: string, message: string) {
  return http.put(`*${path}`, () =>
    HttpResponse.json({ code: "refused", message }, { status: 422 }),
  );
}

describe("notification settings", () => {
  const path = "/settings/notifications";

  it("shows_the_saved_channel_and_quiet_hours_in_the_persons_time_zone", async () => {
    server.use(serveApi(preferencesPath, quietAtNight));
    renderStudio({ plugins, nav: studentNav, path });

    expect(
      await screen.findByRole("combobox", { name: "Send my notifications to" }),
    ).toHaveValue("email");
    expect(screen.getByLabelText("Quiet from")).toHaveValue("22:00");
    expect(screen.getByLabelText("Quiet until")).toHaveValue("07:00");
    expect(
      screen.getByText(
        new RegExp(utcOffsetLabel(browserOffsetMinutes()).replace("+", "\\+")),
      ),
    ).toBeInTheDocument();
  });

  it("saves_a_teams_channel_and_says_where_notifications_now_go", async () => {
    const received: PreferencesChoice[] = [];
    server.use(serveApi(preferencesPath, anyTime), acceptPreferences(received));
    const { user } = renderStudio({ plugins, nav: studentNav, path });

    await user.selectOptions(
      await screen.findByRole("combobox", { name: "Send my notifications to" }),
      "teams",
    );
    expect(screen.getByRole("combobox", { name: "Teams channel" })).toHaveValue(
      "gpu-operations",
    );
    await user.click(
      screen.getByRole("button", { name: "Save notification settings" }),
    );

    expect(
      await screen.findByText(
        "Saved. Notifications go to the Teams channel gpu-operations.",
      ),
    ).toBeInTheDocument();
    expect(received).toEqual([
      {
        channel: "teams",
        teams_channel: "gpu-operations",
        quiet_hours: null,
        utc_offset_minutes: browserOffsetMinutes(),
      },
    ]);
  });

  it("asks_for_both_quiet_hours_times_before_saving", async () => {
    const received: PreferencesChoice[] = [];
    server.use(serveApi(preferencesPath, anyTime), acceptPreferences(received));
    const { user } = renderStudio({ plugins, nav: studentNav, path });

    fireEvent.change(await screen.findByLabelText("Quiet from"), {
      target: { value: "22:00" },
    });
    await user.click(
      screen.getByRole("button", { name: "Save notification settings" }),
    );

    expect(
      screen.getByText(
        "Give both times, or clear both to turn quiet hours off.",
      ),
    ).toBeInTheDocument();
    expect(screen.getByLabelText("Quiet until")).toHaveAttribute(
      "aria-invalid",
      "true",
    );
    expect(received).toEqual([]);
  });

  it("shows_why_the_server_refused_the_settings", async () => {
    server.use(
      serveApi(preferencesPath, quietAtNight),
      refuse(
        preferencesPath,
        "Quiet hours must start and end at different times.",
      ),
    );
    const { user } = renderStudio({ plugins, nav: studentNav, path });

    await user.click(
      await screen.findByRole("button", { name: "Save notification settings" }),
    );

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Quiet hours must start and end at different times.",
    );
  });

  it("offers_teams_only_when_the_server_has_a_teams_channel", async () => {
    server.use(serveApi(preferencesPath, { ...anyTime, teams_channels: [] }));
    renderStudio({ plugins, nav: studentNav, path });

    const channel = await screen.findByRole("combobox", {
      name: "Send my notifications to",
    });
    expect(
      within(channel).queryByRole("option", {
        name: "A Microsoft Teams channel",
      }),
    ).not.toBeInTheDocument();
    expect(
      within(channel).getByRole("option", { name: "Email" }),
    ).toBeInTheDocument();
  });

  it("shows_loading_while_the_settings_are_fetched", async () => {
    server.use(holdApi(preferencesPath));
    renderStudio({ plugins, nav: studentNav, path });

    expect(
      await screen.findByText("Loading your notification settings"),
    ).toBeInTheDocument();
  });

  it("offers_retry_when_the_settings_cannot_be_loaded", async () => {
    server.use(failApi(preferencesPath, 503, "The database did not answer."));
    renderStudio({ plugins, nav: studentNav, path });

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "The database did not answer.",
    );
    expect(
      screen.getByRole("button", { name: "Try again" }),
    ).toBeInTheDocument();
  });

  it("denies_a_person_whose_navigation_has_no_notifications", async () => {
    renderStudio({ plugins, nav: withoutNotifications, path });

    expect(
      await screen.findByRole("heading", {
        name: "You do not have access to this page",
      }),
    ).toBeInTheDocument();
  });
});

describe("notification templates", () => {
  const path = "/admin/notifications/templates";
  const released = {
    topic: "grading.released",
    subject: "Grade released for {{lab}}",
    body: "You scored {{score}} on {{lab}}.",
    updated_at: "2026-12-01T09:30:00Z",
  };

  it("lists_each_template_by_topic", async () => {
    server.use(
      serveApi("/api/notifications/templates", { templates: [released] }),
    );
    renderStudio({ plugins, nav: adminNav, path });

    const table = await screen.findByRole("table", {
      name: "Notification messages",
    });
    const rows = within(table).getAllByRole("row").slice(1);
    expect(rows).toHaveLength(1);
    expect(rows[0]).toHaveTextContent("Grade released");
    expect(rows[0]).toHaveTextContent("grading.released");
    expect(rows[0]).toHaveTextContent("Grade released for {{lab}}");
  });

  it("saves_an_edited_template_under_its_topic", async () => {
    const received: { topic: string; draft: Omit<TemplateDraft, "topic"> }[] =
      [];
    server.use(
      serveApi("/api/notifications/templates", { templates: [released] }),
      http.put(
        "*/api/notifications/templates/:topic",
        async ({ params, request }) => {
          const draft = (await request.json()) as Omit<TemplateDraft, "topic">;
          received.push({ topic: String(params.topic), draft });
          return HttpResponse.json({ ...released, ...draft });
        },
      ),
    );
    const { user } = renderStudio({ plugins, nav: adminNav, path });

    await user.click(
      await screen.findByRole("button", { name: "Edit Grade released" }),
    );
    expect(
      screen.getByRole("heading", { name: "Edit Grade released" }),
    ).toBeInTheDocument();
    expect(screen.getByLabelText("Topic")).toHaveAttribute("readonly");
    const subject = screen.getByLabelText("Subject");
    await user.clear(subject);
    await user.type(subject, "Your grade is ready");
    await user.click(screen.getByRole("button", { name: "Save template" }));

    expect(
      await screen.findByText("Saved the message for Grade released."),
    ).toBeInTheDocument();
    expect(received).toEqual([
      {
        topic: "grading.released",
        draft: { subject: "Your grade is ready", body: released.body },
      },
    ]);
    expect(
      screen.getByRole("heading", { name: "New template" }),
    ).toBeInTheDocument();
  });

  it("shows_why_a_template_was_refused", async () => {
    server.use(
      serveApi("/api/notifications/templates", { templates: [] }),
      refuse(
        "/api/notifications/templates/released",
        "A topic is a plugin id and an event joined by a dot.",
      ),
    );
    const { user } = renderStudio({ plugins, nav: adminNav, path });

    await user.type(await screen.findByLabelText("Topic"), "released");
    await user.type(screen.getByLabelText("Subject"), "Grade released");
    await user.type(screen.getByLabelText("Message"), "Your grade is ready.");
    await user.click(screen.getByRole("button", { name: "Save template" }));

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "A topic is a plugin id and an event joined by a dot.",
    );
  });

  it("invites_the_first_template_when_there_are_none", async () => {
    server.use(serveApi("/api/notifications/templates", { templates: [] }));
    renderStudio({ plugins, nav: adminNav, path });

    expect(
      await screen.findByRole("heading", { name: "No templates yet" }),
    ).toBeInTheDocument();
    expect(
      screen.getByRole("heading", { name: "New template" }),
    ).toBeInTheDocument();
  });

  it("shows_only_denied_to_a_student_the_server_refuses", async () => {
    server.use(
      failApi(
        "/api/notifications/templates",
        403,
        "notifications.configure is required",
      ),
    );
    renderStudio({ plugins, nav: studentNav, path });

    expect(
      await screen.findByRole("heading", {
        name: "You do not have access to this page",
      }),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("form", { name: "Template" }),
    ).not.toBeInTheDocument();
  });
});

describe("notification log", () => {
  const path = "/admin/notifications/deliveries";
  const delivered: NotificationDelivery = {
    id: "0193a5d2-0000-7000-8000-000000000001",
    recipient_name: "Aarav Sharma",
    topic: "grading.released",
    channel: "email",
    address: "aarav.sharma@example.org",
    state: "delivered",
    attempts: 2,
    last_error: null,
    subject: "Grade released for Intro to NumPy",
    deliver_after: "2026-12-01T09:30:00Z",
    delivered_at: "2026-12-01T09:30:20Z",
    created_at: "2026-12-01T09:30:00Z",
  };
  const unreachable: NotificationDelivery = {
    ...delivered,
    id: "0193a5d2-0000-7000-8000-000000000002",
    recipient_name: "Priya Nair",
    address: null,
    state: "failed",
    attempts: 0,
    last_error: "Priya Nair has no email address on record.",
    subject: null,
    delivered_at: null,
  };

  it("shows_each_delivery_with_its_state_in_words", async () => {
    server.use(
      serveApi("/api/notifications/deliveries", {
        deliveries: [delivered, unreachable],
      }),
    );
    renderStudio({ plugins, nav: adminNav, path });

    const table = await screen.findByRole("table", {
      name: "Sent notifications",
    });
    const [first, second] = within(table).getAllByRole("row").slice(1);
    expect(first).toHaveTextContent("Aarav Sharma");
    expect(first).toHaveTextContent("aarav.sharma@example.org");
    expect(first).toHaveTextContent("Delivered");
    expect(first).toHaveTextContent("Grade released");
    expect(first).toHaveTextContent("grading.released");
    expect(first).toHaveTextContent("Grade released for Intro to NumPy");
    expect(second).toHaveTextContent("No address on record");
    expect(second).toHaveTextContent("Failed");
    expect(second).toHaveTextContent(
      "Priya Nair has no email address on record.",
    );
  });

  it("says_when_nothing_has_been_sent", async () => {
    server.use(serveApi("/api/notifications/deliveries", { deliveries: [] }));
    renderStudio({ plugins, nav: adminNav, path });

    expect(
      await screen.findByRole("heading", {
        name: "No notifications have been sent yet",
      }),
    ).toBeInTheDocument();
  });

  it("shows_denied_when_the_server_refuses", async () => {
    server.use(
      failApi(
        "/api/notifications/deliveries",
        403,
        "notifications.configure is required",
      ),
    );
    renderStudio({ plugins, nav: adminNav, path });

    expect(
      await screen.findByRole("heading", {
        name: "You do not have access to this page",
      }),
    ).toBeInTheDocument();
  });
});

describe("delivery card", () => {
  const path = "/settings/notifications";

  it("says_whether_email_and_teams_work_and_sends_a_test", async () => {
    let sent = 0;
    server.use(
      serveApi(preferencesPath, anyTime),
      http.post("*/api/notifications/test", () => {
        sent += 1;
        return HttpResponse.json({ channel: "email" });
      }),
    );
    const { user } = renderStudio({ plugins, nav: studentNav, path });

    const card = await screen.findByRole("region", { name: "Delivery" });
    expect(card).toHaveTextContent("EmailWorking");
    expect(card).toHaveTextContent("1 channel set up: gpu-operations.");
    await user.click(
      within(card).getByRole("button", { name: "Send me a test" }),
    );

    expect(
      await screen.findByText(
        "Test sent to your email address. It should arrive within a minute.",
      ),
    ).toBeInTheDocument();
    expect(sent).toBe(1);
  });

  it("says_when_email_is_not_set_up_and_shows_why_a_test_failed", async () => {
    server.use(
      serveApi(preferencesPath, {
        ...anyTime,
        email_ready: false,
        teams_channels: [],
      }),
      http.post("*/api/notifications/test", () =>
        HttpResponse.json(
          {
            code: "email_not_set_up",
            message:
              "Email is not set up on this server, so a test cannot be sent by email.",
          },
          { status: 409 },
        ),
      ),
    );
    const { user } = renderStudio({ plugins, nav: studentNav, path });

    const card = await screen.findByRole("region", { name: "Delivery" });
    expect(card).toHaveTextContent(
      "Email is not set up on this server (ask IT to set it up).",
    );
    expect(card).toHaveTextContent("Not set up on this server.");
    await user.click(
      within(card).getByRole("button", { name: "Send me a test" }),
    );

    expect(
      await screen.findByText(
        "Email is not set up on this server, so a test cannot be sent by email.",
      ),
    ).toBeInTheDocument();
  });

  it("offers_no_test_while_notifications_are_off", async () => {
    server.use(serveApi(preferencesPath, { ...anyTime, channel: "muted" }));
    renderStudio({ plugins, nav: studentNav, path });

    const card = await screen.findByRole("region", { name: "Delivery" });
    expect(
      within(card).getByRole("button", { name: "Send me a test" }),
    ).toBeDisabled();
    expect(card).toHaveTextContent(
      "Choose email or Teams and save to send a test.",
    );
  });
});
