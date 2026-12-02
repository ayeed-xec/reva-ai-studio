import type { components } from "../api/schema";

type Schemas = components["schemas"];

export const studentModel = "reva-student-chat";

export const gpuBoard: Schemas["GpuBoard"] = {
  read_at: "2026-12-01T09:00:00Z",
  problem: null,
  gpus: [
    {
      node: "worker-2",
      index: 0,
      mig_instance: null,
      memory_used_bytes: 21_474_836_480,
      utilisation_percent: 87,
      temperature_celsius: 64,
      power_watts: 280.5,
    },
    {
      node: "worker-2",
      index: 1,
      mig_instance: null,
      memory_used_bytes: 8_589_934_592,
      utilisation_percent: 35,
      temperature_celsius: 51,
      power_watts: 142,
    },
    {
      node: "worker-1",
      index: 0,
      mig_instance: 1,
      memory_used_bytes: 4_294_967_296,
      utilisation_percent: 12,
      temperature_celsius: 44,
      power_watts: 96,
    },
    {
      node: "worker-1",
      index: 0,
      mig_instance: 2,
      memory_used_bytes: 2_147_483_648,
      utilisation_percent: 0,
      temperature_celsius: 44,
      power_watts: 96,
    },
    {
      node: "worker-1",
      index: 1,
      mig_instance: 1,
      memory_used_bytes: 30_064_771_072,
      utilisation_percent: 92.5,
      temperature_celsius: 58,
      power_watts: 210,
    },
    {
      node: "worker-1",
      index: 1,
      mig_instance: 2,
      memory_used_bytes: null,
      utilisation_percent: null,
      temperature_celsius: null,
      power_watts: null,
    },
  ],
};

export const users: Schemas["UserSummary"][] = [
  {
    id: "0b5e2a52-6f0e-4f43-9a51-3f1f1d0c8a01",
    display_name: "Aarav Sharma",
    persona: "student",
    email: "aarav.sharma@example.edu",
    username: null,
    created_at: "2026-11-20T08:15:00Z",
    cohorts: ["Year 3 Batch 1"],
  },
  {
    id: "0b5e2a52-6f0e-4f43-9a51-3f1f1d0c8a02",
    display_name: "Lakshmi Anand",
    persona: "admin",
    email: null,
    username: "lab.admin",
    created_at: "2026-11-18T10:00:00Z",
    cohorts: [],
  },
];

export const releasePlan: Schemas["ReleasePlan"] = {
  releases: [
    {
      id: "R0",
      tag: "v0.1.0",
      theme: "Sign in, chat and GPU monitoring",
      work_packages: "WP-16",
      demo: "Sign in, chat with the student model, watch four GPUs",
      state: "in_progress",
    },
    {
      id: "R1",
      tag: "v0.2.0",
      theme: "Labs for students",
      work_packages: "WP-17",
      demo: "Open a lab notebook",
      state: "planned",
    },
  ],
};

export function tokenEvents(words: readonly string[]) {
  const tokens = words.map(
    (text) => `event: token\ndata: ${JSON.stringify({ text })}\n\n`,
  );
  const done = `event: done\ndata: ${JSON.stringify({ reason: "stop", prompt_tokens: 4, completion_tokens: words.length })}\n\n`;
  return [...tokens, done];
}
