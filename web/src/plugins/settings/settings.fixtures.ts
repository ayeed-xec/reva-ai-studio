import { http, HttpResponse } from "msw";
import type { ShellNav } from "../../api/client";
import { r0AdminNav } from "../../mocks/navigation";
import type { ConnectionCard, SignInDraft, SignInSettingsView } from "./api";

export const settingsNav: ShellNav = {
  ...r0AdminNav,
  sections: r0AdminNav.sections.map((section) =>
    section.title === "Administration"
      ? {
          ...section,
          entries: [
            ...section.entries,
            {
              plugin: "settings",
              path: "/admin/settings/sign-in",
              label: "Sign-in",
            },
            {
              plugin: "settings",
              path: "/admin/settings/connections",
              label: "Connections",
            },
          ],
        }
      : section,
  ),
};

const saved = { saved_at: "2026-12-01T09:00:00Z", saved_by: "Lakshmi Anand" };

export const fromFile: SignInSettingsView = {
  redirect_uri: "https://studio.example.edu/api/auth/oidc/callback",
  emergency_admin: "studio.emergency",
  now: {
    method: "local",
    source: "file",
    turned_on: null,
    failed_to_start: false,
  },
  file: { mode: "local", issuer: null, client_id: null, access_contact: null },
  draft: null,
};

export const entraDraft: SignInDraft = {
  mode: "entra",
  issuer:
    "https://login.microsoftonline.com/00000000-0000-0000-0000-000000000000/v2.0",
  client_id: "fixture-client-id",
  access_contact: "the AI Lab office",
  saved,
  client_secret: { set_at: "2026-12-01T09:00:00Z", set_by: "Lakshmi Anand" },
  test: null,
  test_waiting: false,
};

export const cards: ConnectionCard[] = [
  {
    connection: "cluster",
    address: "https://rancher.example.edu",
    address_from: "file",
    saved: null,
    token: { from: "file", set: null },
    waiting_for_restart: false,
  },
  {
    connection: "student_router",
    address: null,
    address_from: "missing",
    saved: null,
    token: { from: "missing", set: null },
    waiting_for_restart: false,
  },
  {
    connection: "researcher_router",
    address: "https://models.example.edu/researcher/v1",
    address_from: "file",
    saved: null,
    token: { from: "file", set: null },
    waiting_for_restart: false,
  },
  {
    connection: "prometheus",
    address: "https://prometheus.example.edu",
    address_from: "studio",
    saved,
    token: {
      from: "studio",
      set: { set_at: "2026-12-01T09:00:00Z", set_by: "Lakshmi Anand" },
    },
    waiting_for_restart: false,
  },
  {
    connection: "alertmanager",
    address: "cattle-monitoring-system/alertmanager:9093",
    address_from: "file",
    saved: null,
    token: null,
    waiting_for_restart: false,
  },
];

export const settingsHandlers = [
  http.get("*/api/settings/sign-in", () => HttpResponse.json(fromFile)),
  http.get("*/api/settings/connections", () => HttpResponse.json({ cards })),
];
