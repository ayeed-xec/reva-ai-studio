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

const gib = 1_073_741_824;
const rtx = "NVIDIA RTX PRO 6000 Blackwell Server Edition";

export const overview: Schemas["MonitoringOverview"] = {
  read_at: "2026-12-01T09:00:00Z",
  problem: null,
  summary: {
    gpu_memory_used_bytes: 271 * gib,
    gpu_memory_total_bytes: 382 * gib,
    gpu_node_memory_used_bytes: 324 * gib,
    gpu_node_memory_total_bytes: 1024 * gib,
    devices_total: 6,
    devices_in_use: 4,
    cpu_busy_percent: 38.4,
  },
  devices: [
    {
      node: "worker-1",
      index: 0,
      mig_instance: 1,
      share: null,
      profile: "2g.48gb",
      product: rtx,
      memory_used_bytes: 43 * gib,
      memory_reserved_bytes: 0,
      memory_total_bytes: 47.5 * gib,
      activity_percent: 3,
      temperature_celsius: 48,
      power_watts: 121,
      use: "serving",
      use_label: "Student chat model (Llama-3.2-1B)",
      pods: [{ namespace: "reva-inference", pod: "student-llm-5d9f7-x2k9q" }],
    },
    {
      node: "worker-1",
      index: 0,
      mig_instance: 2,
      share: "R2",
      profile: "2g.48gb",
      product: rtx,
      memory_used_bytes: 0,
      memory_reserved_bytes: 0,
      memory_total_bytes: 47.5 * gib,
      activity_percent: 0,
      temperature_celsius: 48,
      power_watts: 121,
      use: "free",
      use_label: "Free",
      pods: [],
    },
    {
      node: "worker-1",
      index: 1,
      mig_instance: 1,
      share: null,
      profile: "2g.48gb",
      product: rtx,
      memory_used_bytes: 12 * gib,
      memory_reserved_bytes: 0,
      memory_total_bytes: 47.5 * gib,
      activity_percent: 62,
      temperature_celsius: 55,
      power_watts: 233,
      use: "booking",
      use_label: "Researcher booking b-0193",
      pods: [{ namespace: "reva-finetune", pod: "booking-b-0193" }],
    },
    {
      node: "worker-1",
      index: 1,
      mig_instance: 2,
      share: null,
      profile: "2g.48gb",
      product: rtx,
      memory_used_bytes: null,
      memory_reserved_bytes: null,
      memory_total_bytes: null,
      activity_percent: null,
      temperature_celsius: null,
      power_watts: null,
      use: "unknown",
      use_label: "Not known: no memory reading",
      pods: [],
    },
    {
      node: "worker-2",
      index: 0,
      mig_instance: null,
      share: null,
      profile: null,
      product: rtx,
      memory_used_bytes: 85.5 * gib,
      memory_reserved_bytes: 0.5 * gib,
      memory_total_bytes: 95 * gib,
      activity_percent: 41,
      temperature_celsius: 61,
      power_watts: 280.5,
      use: "serving",
      use_label: "Researcher chat model (Qwen2.5-32B)",
      pods: [{ namespace: "reva-inference", pod: "researcher-llm-6c4f2-p8w1m" }],
    },
    {
      node: "worker-2",
      index: 1,
      mig_instance: null,
      share: null,
      profile: null,
      product: rtx,
      memory_used_bytes: 0.5 * gib,
      memory_reserved_bytes: 0.5 * gib,
      memory_total_bytes: 95 * gib,
      activity_percent: 0,
      temperature_celsius: 33,
      power_watts: 35,
      use: "free",
      use_label: "Free",
      pods: [],
    },
  ],
  nodes: [
    {
      node: "cp-1",
      has_gpus: false,
      memory_used_bytes: 12 * gib,
      memory_total_bytes: 32 * gib,
      cpu_busy_percent: 12.5,
      cpu_count: 8,
      top_pods: [],
    },
    {
      node: "worker-1",
      has_gpus: true,
      memory_used_bytes: 112 * gib,
      memory_total_bytes: 512 * gib,
      cpu_busy_percent: 30,
      cpu_count: 128,
      top_pods: [
        { namespace: "reva-inference", pod: "student-llm-5d9f7-x2k9q", memory_bytes: 18 * gib },
      ],
    },
    {
      node: "worker-2",
      has_gpus: true,
      memory_used_bytes: 212 * gib,
      memory_total_bytes: 512 * gib,
      cpu_busy_percent: 55,
      cpu_count: 128,
      top_pods: [
        { namespace: "reva-inference", pod: "researcher-llm-6c4f2-p8w1m", memory_bytes: 40 * gib },
        { namespace: "cattle-monitoring-system", pod: "prometheus-0", memory_bytes: 9 * gib },
      ],
    },
  ],
  serving_collected: false,
  notes: [
    "Serving metrics are not collected yet: the inference pods are not scraped by Prometheus, so latency and queue depth have no data.",
  ],
};

type HistorySample = Schemas["HistorySample"];

const historyWindows: Record<Schemas["HistoryRange"], { seconds: number; step: number }> = {
  "1h": { seconds: 3_600, step: 15 },
  "6h": { seconds: 21_600, step: 90 },
  "24h": { seconds: 86_400, step: 300 },
  "7d": { seconds: 604_800, step: 2_400 },
};

const historyEnd = Date.parse("2026-12-01T09:00:00Z") / 1000;

function isHistoryRange(range: string | null): range is Schemas["HistoryRange"] {
  return range !== null && range in historyWindows;
}

export function historyBoard(range: string | null): Schemas["HistoryBoard"] {
  const chosen = isHistoryRange(range) ? range : "1h";
  const { seconds, step } = historyWindows[chosen];
  const count = seconds / step;
  const wave = (latest: number | null, spread: number, unit: number, gap: boolean) =>
    latest === null
      ? []
      : Array.from({ length: count + 1 }, (_, position) => position).flatMap((position): HistorySample[] => {
          const at = historyEnd - seconds + position * step;
          if (gap && position > count * 0.4 && position < count * 0.5) {
            return position === Math.floor(count * 0.4) + 1 ? [[at, null]] : [];
          }
          return [[at, Math.max(0, latest + spread * Math.sin((position + unit * 7) / 9))]];
        });
  return {
    range: chosen,
    step_seconds: step,
    start: new Date((historyEnd - seconds) * 1000).toISOString(),
    end: new Date(historyEnd * 1000).toISOString(),
    problem: null,
    cluster: {
      gpu_memory_used_bytes: wave(271 * gib, 4 * gib, 0, false),
      gpu_memory_total_bytes: wave(382 * gib, 0, 0, false),
      gpu_node_memory_used_bytes: wave(324 * gib, 8 * gib, 1, false),
      cpu_busy_percent: wave(38, 6, 2, false),
    },
    units: gpuBoard.gpus.map((gpu, unit) => ({
      node: gpu.node,
      index: gpu.index,
      mig_instance: gpu.mig_instance,
      share: null,
      utilisation_percent: wave(gpu.utilisation_percent, 8, unit, unit === 0),
      memory_used_bytes: wave(gpu.memory_used_bytes, 1_073_741_824, unit, false),
      temperature_celsius: wave(gpu.temperature_celsius, 3, unit, false),
      power_watts: wave(gpu.power_watts, 20, unit, false),
    })),
  };
}

export const aidaptivCapacity: Schemas["ClusterCapacity"] = {
  sessions: {
    total: 4,
    in_use: 1,
    free: 3,
    holders: [
      { slot: "finetune-offload-slot-1", user: "ravi" },
      { slot: "finetune-offload-slot-2", user: null },
      { slot: "finetune-offload-slot-3", user: null },
      { slot: "finetune-offload-slot-4", user: null },
    ],
    without_slot: [],
  },
  slices: {
    servers: ["worker-1"],
    total: 4,
    researcher_model: 1,
    bookings: 1,
    aidaptiv: 1,
    other: 1,
    free: 0,
  },
  drives: [
    { claim: "finetune-offload-slot-1", used_bytes: 412_000_000_000, capacity_bytes: 1_000_000_000_000 },
    { claim: "finetune-offload-slot-2", used_bytes: null, capacity_bytes: null },
  ],
  dashboard: "https://grafana.example.test/dashboards?query=NVMe%20Offload",
};

export const users: Schemas["UserSummary"][] = [
  {
    id: "0b5e2a52-6f0e-4f43-9a51-3f1f1d0c8a01",
    display_name: "Aarav Sharma",
    roles: [{ id: "0b5e2a52-6f0e-4f43-9a51-3f1f1d0c8b01", key: "student", name: "Student" }],
    email: "aarav.sharma@example.edu",
    username: null,
    created_at: "2026-11-20T08:15:00Z",
    signed_in_at: "2026-12-01T09:00:00Z",
    disabled_at: null,
    cohorts: ["Year 3 Batch 1"],
  },
  {
    id: "0b5e2a52-6f0e-4f43-9a51-3f1f1d0c8a02",
    display_name: "Lakshmi Anand",
    roles: [{ id: "0b5e2a52-6f0e-4f43-9a51-3f1f1d0c8b04", key: "admin", name: "Admin" }],
    email: null,
    username: "lab.admin",
    created_at: "2026-11-18T10:00:00Z",
    signed_in_at: null,
    disabled_at: null,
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
      state: "released",
      features: [
        "Everyone signs in and lands on a home page made for their role.",
        "Students and teachers chat with the class model.",
      ],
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
