import { screen, within } from "@testing-library/react";
import { http, HttpResponse } from "msw";
import { beforeEach, describe, expect, it } from "vitest";
import { r0FacultyNav } from "../../mocks/navigation";
import { server } from "../../mocks/server";
import { renderStudio } from "../../test/renderStudio";
import { plugins } from "..";
import type {
  ConnectionForm,
  LangfuseForm,
  SignInRulesForm,
  SignInSettingsForm,
  SignInSettingsView,
} from "./api";
import {
  cards,
  entraDraft,
  fromFile,
  langfuseOff,
  settingsHandlers,
  settingsNav,
  signInRules,
} from "./settings.fixtures";

const signIn = "/admin/settings/sign-in";
const connections = "/admin/settings/connections";

beforeEach(() => {
  server.use(...settingsHandlers);
});

type User = ReturnType<typeof renderStudio>["user"];

async function openConnection(user: User, title: string) {
  await user.click(await screen.findByRole("button", { name: `Edit ${title}` }));
  return screen.findByRole("form", { name: `${title} connection` });
}

function serveSignIn(view: SignInSettingsView) {
  server.use(http.get("*/api/settings/sign-in", () => HttpResponse.json(view)));
}

describe("sign-in settings", () => {
  it("shows_what_is_in_force_and_where_it_comes_from", async () => {
    renderStudio({ plugins, nav: settingsNav, path: signIn });

    expect(await screen.findByText("From the server configuration file")).toBeInTheDocument();
    expect(screen.getByText(/password kept by the studio/)).toBeInTheDocument();
    expect(
      screen.getByText(
        /The emergency administrator studio.emergency can always sign in/,
      ),
    ).toBeInTheDocument();
    expect(screen.getByRole("link", { name: "Settings" })).toHaveAttribute("aria-current", "page");
  });

  it("says_when_the_saved_draft_is_not_in_force_yet", async () => {
    serveSignIn({ ...fromFile, draft: entraDraft });
    renderStudio({ plugins, nav: settingsNav, path: signIn });

    expect(await screen.findByText(/The saved settings below are not in force yet/)).toBeInTheDocument();
  });

  it("says_when_the_saved_draft_is_the_one_in_force", async () => {
    serveSignIn({ ...fromFile, draft: { ...entraDraft, differs: false } });
    renderStudio({ plugins, nav: settingsNav, path: signIn });
    expect(await screen.findByText("The saved settings below are the ones in force now.")).toBeInTheDocument();
  });

  it("leaves_the_missing_emergency_administrator_to_the_home_checklist", async () => {
    serveSignIn({ ...fromFile, emergency_admin: null });
    renderStudio({ plugins, nav: settingsNav, path: signIn });

    expect(await screen.findByText("From the server configuration file")).toBeInTheDocument();
    expect(screen.queryByText(/emergency administrator/)).not.toBeInTheDocument();
  });

  it("saves_a_single_sign_on_draft_with_a_write_only_secret", async () => {
    const sent: SignInSettingsForm[] = [];
    server.use(
      http.put("*/api/settings/sign-in", async ({ request }) => {
        sent.push((await request.json()) as SignInSettingsForm);
        return HttpResponse.json({ ...fromFile, draft: entraDraft });
      }),
    );
    const { user } = renderStudio({ plugins, nav: settingsNav, path: signIn });

    await user.click(
      await screen.findByRole("radio", { name: "Microsoft Entra" }),
    );
    expect(
      screen.getByText(/New people get the role of their Microsoft group/),
    ).toBeInTheDocument();
    await user.type(
      screen.getByLabelText("Directory (tenant) ID"),
      "00000000-0000-0000-0000-000000000000",
    );
    await user.type(
      screen.getByLabelText("Application (client) ID"),
      "fixture-client-id",
    );
    await user.type(screen.getByLabelText("Client secret"), "fixture-secret");
    await user.type(
      screen.getByLabelText("Who gives people access"),
      "the AI Lab office",
    );
    expect(screen.getByLabelText("Redirect URI")).toHaveValue(
      "https://studio.example.edu/api/auth/oidc/callback",
    );
    await user.click(screen.getByRole("button", { name: "Save draft" }));

    expect(
      await screen.findByText(
        "Draft saved. Nobody is affected until you turn it on.",
      ),
    ).toBeInTheDocument();
    expect(sent).toEqual([
      {
        mode: "entra",
        tenant_id: "00000000-0000-0000-0000-000000000000",
        issuer: "",
        client_id: "fixture-client-id",
        client_secret: "fixture-secret",
        access_contact: "the AI Lab office",
      },
    ]);
    expect(screen.getByLabelText("Client secret")).toHaveValue("");
    expect(screen.getByText(/Leave empty to keep it/)).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Turn on" })).toBeDisabled();
  });

  it("opens_the_test_in_a_new_tab_and_turns_on_after_it_passes", async () => {
    let view: SignInSettingsView = { ...fromFile, draft: entraDraft };
    server.use(
      http.get("*/api/settings/sign-in", () => HttpResponse.json(view)),
      http.post("*/api/settings/sign-in/test", () => {
        view = { ...view, draft: { ...entraDraft, test_waiting: true } };
        return HttpResponse.json({ open: "/api/auth/oidc/trial" });
      }),
      http.post("*/api/settings/sign-in/turn-on", () =>
        HttpResponse.json({
          ...view,
          now: {
            method: "oidc",
            source: "studio",
            turned_on: entraDraft.saved,
            failed_to_start: false,
          },
        }),
      ),
    );
    const { user } = renderStudio({ plugins, nav: settingsNav, path: signIn });

    await user.click(
      await screen.findByRole("button", { name: "Test sign-in" }),
    );

    expect(
      await screen.findByRole("link", {
        name: "Open the test sign-in in a new tab",
      }),
    ).toHaveAttribute("target", "_blank");
    expect(
      await screen.findByText(/Waiting for the test in the other tab/),
    ).toBeInTheDocument();

    view = {
      ...view,
      draft: {
        ...entraDraft,
        test: {
          result: "passed",
          at: "2026-12-01T09:10:00Z",
          account: "Lakshmi Anand",
        },
      },
    };
    serveSignIn(view);
    expect(
      await screen.findByText(/Passed. Lakshmi Anand signed in/, undefined, {
        timeout: 4000,
      }),
    ).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Turn on" }));
    await user.click(
      screen.getByRole("button", { name: "Turn on for everyone" }),
    );

    expect(
      await screen.findByText(
        "The new sign-in settings are on. People already signed in stay signed in.",
      ),
    ).toBeInTheDocument();
    expect(
      screen.getByText(/People sign in with their Microsoft account/),
    ).toBeInTheDocument();
  });

  it("does_not_offer_single_sign_on_without_an_emergency_administrator", async () => {
    serveSignIn({
      ...fromFile,
      emergency_admin: null,
      draft: {
        ...entraDraft,
        test: {
          result: "passed",
          at: "2026-12-01T09:10:00Z",
          account: "Lakshmi Anand",
        },
      },
    });
    renderStudio({ plugins, nav: settingsNav, path: signIn });

    expect(
      await screen.findByText(/Ask IT to name an emergency administrator/),
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "Turn on" })).toBeDisabled();
  });

  it("explains_a_failed_test_in_one_sentence", async () => {
    serveSignIn({
      ...fromFile,
      draft: {
        ...entraDraft,
        test: {
          result: "failed",
          at: "2026-12-01T09:10:00Z",
          reason: "Microsoft refused the client secret.",
        },
      },
    });
    renderStudio({ plugins, nav: settingsNav, path: signIn });

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Failed. Microsoft refused the client secret.",
    );
    expect(screen.getByRole("button", { name: "Turn on" })).toBeDisabled();
  });

  it("warns_when_saved_single_sign_on_could_not_start", async () => {
    serveSignIn({
      ...fromFile,
      now: {
        ...fromFile.now,
        method: "emergency_only",
        source: "studio",
        failed_to_start: true,
      },
    });
    renderStudio({ plugins, nav: settingsNav, path: signIn });

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "could not start, so only the emergency administrator can sign in",
    );
    expect(
      screen.getByText("Only the emergency administrator can sign in."),
    ).toBeInTheDocument();
  });

  it("denies_a_faculty_member", async () => {
    renderStudio({ plugins, nav: r0FacultyNav, path: signIn });

    expect(
      await screen.findByRole("heading", {
        name: "You do not have access to this page",
      }),
    ).toBeInTheDocument();
  });
});

describe("sign-in rules", () => {
  const group = "1b2c3d4e-0000-4a5b-8c6d-7e8f9a0b1c2d";
  const withGroup: SignInSettingsView = {
    ...fromFile,
    rules: { ...signInRules, groups: [{ group, role: "faculty" }] },
  };

  it("shows_the_accepted_domains_and_saves_them_with_the_default_role", async () => {
    const sent: SignInRulesForm[] = [];
    server.use(
      http.put("*/api/settings/sign-in/rules", async ({ request }) => {
        const form = (await request.json()) as SignInRulesForm;
        sent.push(form);
        return HttpResponse.json({
          ...fromFile,
          rules: { ...signInRules, ...form },
        });
      }),
    );
    const { user } = renderStudio({ plugins, nav: settingsNav, path: signIn });

    const domains = await screen.findByLabelText("Accepted email domains");
    expect(domains).toHaveValue("reva.edu.in\nrace.reva.edu.in");
    expect(
      screen.getByLabelText("Role for people in no mapped group"),
    ).toHaveValue("inference_only");
    expect(screen.queryByText(/No restriction/)).not.toBeInTheDocument();
    await user.type(domains, "\npartner.example.org");
    await user.selectOptions(
      screen.getByLabelText("Role for people in no mapped group"),
      "Student",
    );
    await user.click(screen.getByRole("button", { name: "Save rules" }));

    expect(
      await screen.findByText(
        "Saved. This applies from the next single sign-on.",
      ),
    ).toBeInTheDocument();
    expect(sent).toEqual([
      {
        accepted_domains: [
          "reva.edu.in",
          "race.reva.edu.in",
          "partner.example.org",
        ],
        default_role: "student",
      },
    ]);
  });

  it("says_that_an_empty_list_of_domains_means_no_restriction", async () => {
    const sent: SignInRulesForm[] = [];
    server.use(
      http.put("*/api/settings/sign-in/rules", async ({ request }) => {
        const form = (await request.json()) as SignInRulesForm;
        sent.push(form);
        return HttpResponse.json({
          ...fromFile,
          rules: { ...signInRules, ...form },
        });
      }),
    );
    const { user } = renderStudio({ plugins, nav: settingsNav, path: signIn });

    await user.clear(await screen.findByLabelText("Accepted email domains"));

    expect(
      screen.getByText(
        /No restriction: with an empty list, anyone in the Microsoft directory can sign in/,
      ),
    ).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "Save rules" }));
    expect(sent).toEqual([]);
    await user.click(
      screen.getByRole("button", { name: "Remove the restriction" }),
    );
    expect(
      await screen.findByText(
        "Saved. This applies from the next single sign-on.",
      ),
    ).toBeInTheDocument();
    expect(sent).toEqual([
      { accepted_domains: [], default_role: "inference_only" },
    ]);
    expect(screen.getByText(/No restriction/)).toBeInTheDocument();
  });

  it("shows_a_refused_domain_in_the_servers_words", async () => {
    server.use(
      http.put("*/api/settings/sign-in/rules", () =>
        HttpResponse.json(
          {
            error:
              "`reva` is not an email domain. Enter only the part after the @ sign, such as reva.edu.in.",
            code: "invalid_setting",
            request_id: "fixture-request",
          },
          { status: 422 },
        ),
      ),
    );
    const { user } = renderStudio({ plugins, nav: settingsNav, path: signIn });

    await user.click(await screen.findByRole("button", { name: "Save rules" }));

    expect(await screen.findByRole("alert")).toHaveTextContent(
      "`reva` is not an email domain.",
    );
  });

  it("says_so_when_no_group_is_mapped", async () => {
    renderStudio({ plugins, nav: settingsNav, path: signIn });

    expect(
      await screen.findByText(/No group is mapped. Everyone who signs in gets/),
    ).toBeInTheDocument();
    expect(
      screen.queryByRole("table", {
        name: "Microsoft groups and the roles they give",
      }),
    ).not.toBeInTheDocument();
  });

  it("lists_the_configuration_file_mapping_while_nothing_is_mapped_here", async () => {
    serveSignIn({
      ...fromFile,
      rules: { ...signInRules, file_groups: [{ group, role: "student" }] },
    });
    renderStudio({ plugins, nav: settingsNav, path: signIn });

    expect(
      await screen.findByText(
        /the mapping in the server configuration file is used/,
      ),
    ).toBeInTheDocument();
    expect(screen.getByText("gives Student")).toBeInTheDocument();
  });

  it("adds_a_group_with_its_role", async () => {
    const sent: { group: string; role: string }[] = [];
    server.use(
      http.put(
        "*/api/settings/sign-in/groups/:group",
        async ({ request, params }) => {
          const { role } = (await request.json()) as { role: string };
          sent.push({ group: String(params.group), role });
          return HttpResponse.json(withGroup);
        },
      ),
    );
    const { user } = renderStudio({ plugins, nav: settingsNav, path: signIn });

    await user.type(await screen.findByLabelText("Group Object ID"), group);
    await user.selectOptions(screen.getByLabelText("Role it gives"), "Faculty");
    await user.click(screen.getByRole("button", { name: "Add group" }));

    const table = await screen.findByRole("table", {
      name: "Microsoft groups and the roles they give",
    });
    expect(sent).toEqual([{ group, role: "faculty" }]);
    expect(within(table).getByText(group)).toBeInTheDocument();
    expect(within(table).getByText("Faculty")).toBeInTheDocument();
    expect(screen.getByLabelText("Group Object ID")).toHaveValue("");
  });

  it("edits_the_role_of_a_mapped_group", async () => {
    const sent: { group: string; role: string }[] = [];
    serveSignIn(withGroup);
    server.use(
      http.put(
        "*/api/settings/sign-in/groups/:group",
        async ({ request, params }) => {
          const { role } = (await request.json()) as { role: string };
          sent.push({ group: String(params.group), role });
          return HttpResponse.json({
            ...fromFile,
            rules: { ...signInRules, groups: [{ group, role }] },
          });
        },
      ),
    );
    const { user } = renderStudio({ plugins, nav: settingsNav, path: signIn });

    await user.click(
      await screen.findByRole("button", { name: `Edit group ${group}` }),
    );
    await user.selectOptions(
      screen.getByLabelText(`Role for group ${group}`),
      "Student",
    );
    await user.click(
      screen.getByRole("button", { name: `Save role for group ${group}` }),
    );

    const table = await screen.findByRole("table", {
      name: "Microsoft groups and the roles they give",
    });
    expect(await within(table).findByText("Student")).toBeInTheDocument();
    expect(sent).toEqual([{ group, role: "student" }]);
    expect(
      screen.getByRole("button", { name: `Edit group ${group}` }),
    ).toBeInTheDocument();
  });

  it("removes_a_group_only_after_confirming", async () => {
    const removed: string[] = [];
    serveSignIn(withGroup);
    server.use(
      http.delete("*/api/settings/sign-in/groups/:group", ({ params }) => {
        removed.push(String(params.group));
        return HttpResponse.json(fromFile);
      }),
    );
    const { user } = renderStudio({ plugins, nav: settingsNav, path: signIn });

    await user.click(
      await screen.findByRole("button", { name: `Remove group ${group}` }),
    );
    const dialog = screen.getByRole("dialog", { name: "Remove this group?" });
    expect(
      within(dialog).getByText(/This is the last mapped group/),
    ).toBeInTheDocument();
    expect(removed).toEqual([]);
    await user.click(
      within(dialog).getByRole("button", { name: "Remove group" }),
    );

    expect(await screen.findByText("Group removed.")).toBeInTheDocument();
    expect(removed).toEqual([group]);
    expect(
      screen.getByText(/No group is mapped. Everyone who signs in gets/),
    ).toBeInTheDocument();
  });

  it("names_a_mapped_role_that_no_longer_exists", async () => {
    serveSignIn({
      ...fromFile,
      rules: { ...signInRules, groups: [{ group, role: "visiting_staff" }] },
    });
    renderStudio({ plugins, nav: settingsNav, path: signIn });

    expect(
      await screen.findByText("visiting_staff (no longer a role)"),
    ).toBeInTheDocument();
  });
});

describe("connections", () => {
  it("shows_each_connection_and_where_its_values_come_from", async () => {
    const { user } = renderStudio({ plugins, nav: settingsNav, path: connections });

    await screen.findByRole("button", { name: "Edit Cluster" });
    expect(screen.queryByRole("form")).not.toBeInTheDocument();
    const cluster = await openConnection(user, "Cluster");
    expect(within(cluster).getByLabelText("Rancher address")).toHaveValue(
      "https://rancher.example.edu",
    );
    expect(
      within(cluster).getByText(/Read from a file named in the server configuration file/),
    ).toBeInTheDocument();
    expect(
      within(cluster).getByText(/^From the server configuration file/),
    ).toBeInTheDocument();
    const router = await openConnection(user, "Class model router");
    expect(
      within(router).getByRole("button", { name: "Check connection" }),
    ).toBeDisabled();
    expect(screen.getAllByText("Not set")).toHaveLength(2);
    const researcher = await openConnection(user, "Researcher model router");
    expect(within(researcher).getByLabelText("Router address")).toHaveValue(
      "https://models.example.edu/researcher/v1",
    );
    expect(within(researcher).getByLabelText("Router API key")).toHaveValue("");
    expect(
      within(researcher).getByRole("button", { name: "Check connection" }),
    ).toBeEnabled();
    expect(
      screen.queryByLabelText("Alertmanager token"),
    ).not.toBeInTheDocument();
  });

  it("saves_a_token_without_showing_it_and_says_it_is_in_use", async () => {
    const sent: ConnectionForm[] = [];
    server.use(
      http.put("*/api/settings/connections/prometheus", async ({ request }) => {
        sent.push((await request.json()) as ConnectionForm);
        return HttpResponse.json(cards[2]);
      }),
    );
    const { user } = renderStudio({
      plugins,
      nav: settingsNav,
      path: connections,
    });

    const prometheus = await openConnection(user, "Prometheus");
    await user.type(
      within(prometheus).getByLabelText("Prometheus token"),
      "fixture-token",
    );
    await user.click(within(prometheus).getByRole("button", { name: "Save" }));

    expect(
      await screen.findByText("Prometheus saved and in use."),
    ).toBeInTheDocument();
    expect(sent).toEqual([
      { address: "https://prometheus.example.edu", token: "fixture-token" },
    ]);
    expect(
      within(
        screen.getByRole("form", { name: "Prometheus connection" }),
      ).getByLabelText("Prometheus token"),
    ).toHaveValue("");
    expect(screen.queryByText(/restart/i)).not.toBeInTheDocument();
  });

  it("reports_a_check_in_plain_words", async () => {
    server.use(
      http.post("*/api/settings/connections/cluster/check", () =>
        HttpResponse.json({
          connected: false,
          message:
            "rancher.example.edu answered but did not accept the token. Paste a fresh token and save, then check again.",
        }),
      ),
    );
    const { user } = renderStudio({
      plugins,
      nav: settingsNav,
      path: connections,
    });

    const cluster = await openConnection(user, "Cluster");
    await user.click(
      within(cluster).getByRole("button", { name: "Check connection" }),
    );

    expect(await within(cluster).findByRole("status")).toHaveTextContent(
      "did not accept the token",
    );
  });
});

describe("check all", () => {
  it("tests_every_connection_that_is_set_and_shows_the_problem_in_the_list", async () => {
    const asked: string[] = [];
    server.use(
      http.post(
        "*/api/settings/connections/:connection/check",
        ({ params }) => {
          const name = String(params.connection);
          asked.push(name);
          return HttpResponse.json({
            connected: name !== "cluster",
            message:
              name === "cluster"
                ? "rancher.example.edu did not answer."
                : "Connected.",
          });
        },
      ),
    );
    const { user } = renderStudio({
      plugins,
      nav: settingsNav,
      path: connections,
    });

    await user.click(await screen.findByRole("button", { name: "Check all" }));

    expect(await screen.findByText("Problem")).toBeInTheDocument();
    expect(screen.getByRole("alert")).toHaveTextContent(
      "rancher.example.edu did not answer.",
    );
    expect(screen.getAllByText("Connected").length).toBeGreaterThan(0);
    expect(asked).toContain("cluster");
  });

  it("does_not_check_an_address_that_is_not_saved", async () => {
    const { user } = renderStudio({
      plugins,
      nav: settingsNav,
      path: connections,
    });

    const cluster = await openConnection(user, "Cluster");
    await user.type(within(cluster).getByLabelText("Rancher address"), "x");

    expect(within(cluster).getByText("Not saved yet.")).toBeInTheDocument();
    expect(
      within(cluster).getByRole("button", { name: "Check connection" }),
    ).toBeDisabled();
  });
});

describe("langfuse", () => {
  it("saves_the_settings_with_a_write_only_secret_and_checks_them", async () => {
    const sent: LangfuseForm[] = [];
    server.use(
      http.put("*/api/settings/langfuse", async ({ request }) => {
        const form = (await request.json()) as LangfuseForm;
        sent.push(form);
        return HttpResponse.json({
          ...langfuseOff,
          enabled: form.enabled,
          host: form.host,
          public_key: form.public_key,
          sample_rate: form.sample_rate,
          capture_content: form.capture_content,
          from: "studio",
          saved: { saved_at: "2026-12-05T09:00:00Z", saved_by: "Admin" },
          secret_key: {
            from: "studio",
            set: { set_at: "2026-12-05T09:00:00Z", set_by: "Admin" },
          },
        });
      }),
      http.post("*/api/settings/langfuse/check", () =>
        HttpResponse.json({
          connected: true,
          message:
            "Connected. Langfuse at langfuse.gpu.reva.edu.in accepted the project keys.",
        }),
      ),
    );
    const { user } = renderStudio({
      plugins,
      nav: settingsNav,
      path: connections,
    });

    const card = await openConnection(user, "Langfuse");
    expect(
      within(card).getByRole("button", { name: "Check connection" }),
    ).toBeDisabled();
    await user.click(
      within(card).getByRole("checkbox", {
        name: "Send model-call traces to Langfuse",
      }),
    );
    await user.type(
      within(card).getByLabelText("Langfuse address"),
      "https://langfuse.gpu.reva.edu.in",
    );
    await user.type(within(card).getByLabelText("Public key"), "pk-lf-1");
    await user.type(within(card).getByLabelText("Secret key"), "sk-lf-1");
    await user.clear(within(card).getByLabelText("Share of calls to send"));
    await user.type(
      within(card).getByLabelText("Share of calls to send"),
      "0.25",
    );
    await user.click(
      within(card).getByRole("checkbox", {
        name: "Keep prompt and answer text",
      }),
    );
    await user.click(within(card).getByRole("button", { name: "Save" }));

    const saved = await screen.findByRole("form", {
      name: "Langfuse connection",
    });
    expect(await within(saved).findByText(/Set on/)).toBeInTheDocument();
    expect(sent).toEqual([
      {
        enabled: true,
        host: "https://langfuse.gpu.reva.edu.in",
        public_key: "pk-lf-1",
        secret_key: "sk-lf-1",
        sample_rate: 0.25,
        capture_content: false,
      },
    ]);
    expect(within(saved).getByLabelText("Secret key")).toHaveValue("");
    await user.click(
      within(saved).getByRole("button", { name: "Check connection" }),
    );
    expect(await within(saved).findByRole("status")).toHaveTextContent(
      "accepted the project keys",
    );
  });
});
