import { http, HttpResponse } from "msw";
import type { ShellNav } from "../../api/client";
import { r0AdminNav } from "../../mocks/navigation";
import type {
  ConnectionCard,
  FeatureCard,
  LangfuseView,
  SignInDraft,
  SignInRules,
  SignInSettingsView,
} from "./api";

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
            {
              plugin: "settings",
              path: "/admin/settings/features",
              label: "Features",
            },
          ],
        }
      : section,
  ),
};

const saved = { saved_at: "2026-12-01T09:00:00Z", saved_by: "Lakshmi Anand" };

export const signInRules: SignInRules = {
  accepted_domains: ["reva.edu.in", "race.reva.edu.in"],
  default_role: "inference_only",
  roles: [
    { key: "admin", name: "Admin" },
    { key: "faculty", name: "Faculty" },
    { key: "inference_only", name: "Inference only" },
    { key: "student", name: "Student" },
  ],
  groups: [],
  file_groups: [],
};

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
  rules: signInRules,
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
  differs: true,
};

export const cards: ConnectionCard[] = [
  {
    connection: "cluster",
    address: "https://rancher.example.edu",
    address_from: "file",
    saved: null,
    token: { from: "file", set: null },
  },
  {
    connection: "student_router",
    address: null,
    address_from: "missing",
    saved: null,
    token: { from: "missing", set: null },
  },
  {
    connection: "researcher_router",
    address: "https://models.example.edu/researcher/v1",
    address_from: "file",
    saved: null,
    token: { from: "file", set: null },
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
  },
  {
    connection: "alertmanager",
    address: "cattle-monitoring-system/alertmanager:9093",
    address_from: "file",
    saved: null,
    token: null,
  },
];

export const langfuseOff: LangfuseView = {
  enabled: false,
  host: null,
  public_key: null,
  sample_rate: 1,
  capture_content: true,
  from: "missing",
  saved: null,
  secret_key: { from: "missing", set: null },
  dropped: 0,
};

export const batchThree = "6f1c1d5e-0000-4000-8000-000000000003";
export const batchFour = "6f1c1d5e-0000-4000-8000-000000000004";

export const featureCards: FeatureCard[] = [
  {
    id: "people",
    title: "People",
    summary: "Accounts, batches and class lists.",
    always_on: true,
    on: true,
    saved: null,
    policies: [],
  },
  {
    id: "booking",
    title: "GPU booking",
    summary: "Book a share of a GPU for a set time.",
    always_on: false,
    on: true,
    saved: null,
    policies: [
      {
        key: "booking.aidaptiv",
        label: "Researchers can book aiDAPTIV sessions",
        help: "Lets researchers with cluster access choose an aiDAPTIV session when they book.",
        kind: "flag",
        default: false,
        value: false,
      },
    ],
  },
  {
    id: "finetune",
    title: "Fine-tuning",
    summary: "Fine-tune a small model on the class GPU.",
    always_on: false,
    on: true,
    saved,
    policies: [
      {
        key: "finetune.class_batches",
        label: "Batches that may fine-tune in class",
        help: "Students in other batches cannot start class runs.",
        kind: "batches",
        value: { all: true, batches: [] },
      },
    ],
  },
  {
    id: "office-hours",
    title: "Office hours",
    summary: "Extra pages your university adds to the studio.",
    always_on: false,
    on: false,
    saved: null,
    policies: [
      {
        key: "office-hours.faculty_install",
        label: "Who may add add-ons",
        help: "Faculty can add add-ons for their courses when this allows it.",
        kind: "choice",
        options: [
          { value: "admins_only", label: "Only administrators" },
          {
            value: "faculty_with_approval",
            label: "Faculty, with an administrator's approval",
          },
          {
            value: "faculty_without_approval",
            label: "Faculty, without approval",
          },
        ],
        default: "admins_only",
        value: "admins_only",
      },
    ],
  },
  {
    id: "extensions",
    title: "Add-ons",
    summary: "Extra tools from outside the studio.",
    always_on: false,
    on: true,
    saved: null,
    policies: [],
  },
];

export const settingsHandlers = [
  http.get("*/api/settings/features", () =>
    HttpResponse.json({ features: featureCards }),
  ),
  http.get("*/api/people/cohorts", () =>
    HttpResponse.json({
      cohorts: [
        {
          id: batchThree,
          name: "B.Tech AI 2026 Section A",
          programme: null,
          year_of_study: 3,
          enrolled: 60,
          faculty: [],
        },
        {
          id: batchFour,
          name: "B.Tech AI 2026 Section B",
          programme: null,
          year_of_study: 3,
          enrolled: 58,
          faculty: [],
        },
      ],
    }),
  ),
  http.get("*/api/settings/sign-in", () => HttpResponse.json(fromFile)),
  http.get("*/api/settings/connections", () => HttpResponse.json({ cards })),
  http.get("*/api/settings/langfuse", () => HttpResponse.json(langfuseOff)),
];
