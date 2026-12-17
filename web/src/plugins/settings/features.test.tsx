import { screen, within } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it } from "vitest";
import { r0FacultyNav } from "../../mocks/navigation";
import { server } from "../../mocks/server";
import { renderStudio } from "../../test/renderStudio";
import { plugins } from "..";
import type { FeatureCard, FeatureChange, FeatureForm } from "./api";
import {
  batchThree,
  featureCards,
  settingsHandlers,
  settingsNav,
} from "./settings.fixtures";

const features = "/admin/settings/features";

beforeEach(() => {
  server.use(...settingsHandlers);
});

function cardOf(id: string): FeatureCard {
  const card = featureCards.find((each) => each.id === id);
  if (card === undefined) {
    throw new Error(`no fixture for ${id}`);
  }
  return card;
}

function recordSaves(changes: (form: FeatureForm) => FeatureChange[]) {
  const sent: { feature: string; form: FeatureForm }[] = [];
  server.use(
    http.put(
      "*/api/settings/features/:feature",
      async ({ request, params }) => {
        const feature = String(params.feature);
        const form = (await request.json()) as FeatureForm;
        sent.push({ feature, form });
        const card = cardOf(feature);
        return HttpResponse.json({
          feature: {
            ...card,
            on: form.on,
            policies: card.policies.map((policy) => ({
              ...policy,
              value: form.policy?.[policy.key] ?? policy.value,
            })),
          },
          changes: changes(form),
        });
      },
    ),
  );
  return sent;
}

function serveRunningWork(work: string[]) {
  const asked: string[] = [];
  server.use(
    http.get("*/api/settings/features/:feature/running-work", ({ params }) => {
      asked.push(String(params.feature));
      return HttpResponse.json({ work });
    }),
  );
  return asked;
}

describe("features", () => {
  it("shows_one_card_per_feature_with_its_switch_and_rules", async () => {
    renderStudio({ plugins, nav: settingsNav, path: features });

    const built = await screen.findByRole("form", {
      name: "What's new feature",
    });
    expect(screen.getByRole("link", { name: "Features" })).toBeInTheDocument();
    expect(screen.getByText("Always on")).toBeInTheDocument();
    expect(within(built).getByText(/tells everyone which version they are using/)).toBeInTheDocument();
    expect(
      within(built).queryByRole("button", { name: "Save" }),
    ).not.toBeInTheDocument();
    expect(
      screen.getByRole("switch", { name: "GPU booking is on" }),
    ).toBeChecked();
    expect(
      screen.getByRole("switch", { name: "Add-ons is on" }),
    ).not.toBeChecked();
    expect(
      screen.getByText(
        "Off: nobody sees it in the menu and its pages say it is turned off.",
      ),
    ).toBeInTheDocument();
    const booking = screen.getByRole("form", { name: "GPU booking feature" });
    expect(
      within(booking).getByText("Book a share of a GPU for a set time."),
    ).toBeInTheDocument();
    expect(
      within(booking).getByRole("checkbox", {
        name: "Researchers can book aiDAPTIV sessions",
      }),
    ).not.toBeChecked();
    expect(
      within(booking).getByRole("button", { name: "Save" }),
    ).toBeDisabled();
    expect(screen.getByLabelText("Who may add add-ons")).toHaveValue(
      "admins_only",
    );
    expect(
      screen.getByText(/Last changed .* by Lakshmi Anand\./),
    ).toBeInTheDocument();
  });

  it("saves_a_rule_and_shows_what_changed", async () => {
    const sent = recordSaves(() => [
      {
        field: "booking.aidaptiv",
        label: "Researchers can book aiDAPTIV sessions",
        before: false,
        after: true,
      },
    ]);
    const { user } = renderStudio({
      plugins,
      nav: settingsNav,
      path: features,
    });

    const booking = await screen.findByRole("form", {
      name: "GPU booking feature",
    });
    await user.click(
      within(booking).getByRole("checkbox", {
        name: "Researchers can book aiDAPTIV sessions",
      }),
    );
    await user.click(within(booking).getByRole("button", { name: "Save" }));

    expect(
      await within(booking).findByText(
        "Researchers can book aiDAPTIV sessions: was Off, now On",
      ),
    ).toBeInTheDocument();
    expect(
      within(booking).getByText("Saved. What changed:"),
    ).toBeInTheDocument();
    expect(sent).toEqual([
      {
        feature: "booking",
        form: { on: true, policy: { "booking.aidaptiv": true } },
      },
    ]);
  });

  it("asks_before_turning_off_a_feature_with_running_work", async () => {
    const asked = serveRunningWork([
      "1 booked GPU session is running. It keeps running until its booking ends.",
    ]);
    const sent = recordSaves(() => [
      { field: "on", label: "Turned on", before: true, after: false },
    ]);
    const { user } = renderStudio({
      plugins,
      nav: settingsNav,
      path: features,
    });

    await user.click(
      await screen.findByRole("switch", { name: "GPU booking is on" }),
    );
    const booking = screen.getByRole("form", { name: "GPU booking feature" });
    await user.click(within(booking).getByRole("button", { name: "Save" }));

    const dialog = await screen.findByRole("dialog", {
      name: "Turn off GPU booking?",
    });
    expect(
      within(dialog).getByText(
        "1 booked GPU session is running. It keeps running until its booking ends.",
      ),
    ).toBeInTheDocument();
    await user.click(
      within(dialog).getByRole("button", { name: "Keep it on" }),
    );
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(sent).toEqual([]);

    await user.click(within(booking).getByRole("button", { name: "Save" }));
    await user.click(
      within(
        await screen.findByRole("dialog", { name: "Turn off GPU booking?" }),
      ).getByRole("button", { name: "Turn it off" }),
    );

    expect(await within(booking).findByText("Turned off")).toBeInTheDocument();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(asked).toEqual(["booking", "booking"]);
    expect(sent).toEqual([
      {
        feature: "booking",
        form: { on: false, policy: { "booking.aidaptiv": false } },
      },
    ]);
  });

  it("turns_off_without_asking_when_nothing_is_running", async () => {
    serveRunningWork([]);
    const sent = recordSaves(() => [
      { field: "on", label: "Turned on", before: true, after: false },
    ]);
    const { user } = renderStudio({
      plugins,
      nav: settingsNav,
      path: features,
    });

    await user.click(
      await screen.findByRole("switch", { name: "Fine-tuning is on" }),
    );
    const finetune = screen.getByRole("form", { name: "Fine-tuning feature" });
    await user.click(within(finetune).getByRole("button", { name: "Save" }));

    expect(await within(finetune).findByText("Turned off")).toBeInTheDocument();
    expect(screen.queryByRole("dialog")).not.toBeInTheDocument();
    expect(sent.map(({ form }) => form.on)).toEqual([false]);
  });

  it("limits_class_fine_tuning_to_the_batches_chosen", async () => {
    const sent = recordSaves(() => [
      {
        field: "finetune.class_batches",
        label: "Batches that may fine-tune in class",
        before: { all: true, batches: [] },
        after: { all: false, batches: [batchThree] },
      },
    ]);
    const { user } = renderStudio({
      plugins,
      nav: settingsNav,
      path: features,
    });

    const finetune = await screen.findByRole("form", {
      name: "Fine-tuning feature",
    });
    await user.click(
      within(finetune).getByRole("radio", {
        name: "Only the batches I choose",
      }),
    );
    expect(
      within(finetune).getByText(
        "Choose at least one batch, or allow every batch.",
      ),
    ).toBeInTheDocument();
    expect(
      within(finetune).getByRole("button", { name: "Save" }),
    ).toBeDisabled();
    await user.click(
      await within(finetune).findByRole("checkbox", {
        name: "B.Tech AI 2026 Section A",
      }),
    );
    await user.click(within(finetune).getByRole("button", { name: "Save" }));

    expect(
      await within(finetune).findByText(
        "Batches that may fine-tune in class: was Every batch, now B.Tech AI 2026 Section A",
      ),
    ).toBeInTheDocument();
    expect(sent).toEqual([
      {
        feature: "finetune",
        form: {
          on: true,
          policy: {
            "finetune.class_batches": { all: false, batches: [batchThree] },
          },
        },
      },
    ]);
  });

  it("shows_why_a_save_was_refused", async () => {
    server.use(
      http.put("*/api/settings/features/:feature", () =>
        HttpResponse.json(
          {
            type: "about:blank",
            title: "Who may add add-ons: choose one of the listed options.",
            status: 422,
            code: "invalid_setting",
          },
          {
            status: 422,
            headers: { "content-type": "application/problem+json" },
          },
        ),
      ),
    );
    const { user } = renderStudio({
      plugins,
      nav: settingsNav,
      path: features,
    });

    await user.selectOptions(
      await screen.findByLabelText("Who may add add-ons"),
      "faculty_with_approval",
    );
    const addons = screen.getByRole("form", { name: "Add-ons feature" });
    await user.click(within(addons).getByRole("button", { name: "Save" }));

    expect(await within(addons).findByRole("alert")).toBeInTheDocument();
  });

  it("denies_a_faculty_member", async () => {
    renderStudio({ plugins, nav: r0FacultyNav, path: features });

    expect(
      await screen.findByRole("heading", {
        name: "You do not have access to this page",
      }),
    ).toBeInTheDocument();
  });
});
