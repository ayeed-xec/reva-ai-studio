import { useQuery } from "@tanstack/react-query";
import type { ReactNode } from "react";
import { Meter } from "../../ui/Meter";
import { Panel } from "../../ui/Panel";
import { Pill, type PillTone } from "../../ui/Pill";
import { EmptyState } from "../../ui/states";
import { overviewQuery, type GpuDeviceCard, type MonitoringOverview } from "./api";
import { celsius, deviceTitle, gibibytes, percent, reading, share, watts } from "./format";

const uses: Record<GpuDeviceCard["use"], { label: string; tone: PillTone }> = {
  free: { label: "Free", tone: "ok" },
  serving: { label: "Serving", tone: "info" },
  booking: { label: "Booked", tone: "info" },
  training: { label: "Training", tone: "info" },
  notebook: { label: "Notebook", tone: "info" },
  other: { label: "In use", tone: "neutral" },
  unknown: { label: "Unknown", tone: "warn" },
};

const preallocatedShare = 0.5;
const quietActivity = 20;

function looksPreallocated(device: GpuDeviceCard) {
  return (
    device.use === "serving" &&
    device.memory_used_bytes !== null &&
    device.memory_total_bytes !== null &&
    device.memory_total_bytes > 0 &&
    device.memory_used_bytes / device.memory_total_bytes >= preallocatedShare &&
    (device.activity_percent === null || device.activity_percent < quietActivity)
  );
}

export function shareLabel(device: Pick<GpuDeviceCard, "mig_instance" | "profile" | "share">) {
  if (device.mig_instance === null) {
    return "Whole GPU";
  }
  const size = device.profile === null ? undefined : /(\d+)gb/i.exec(device.profile)?.[1];
  const kind = size === undefined ? "GPU share" : `GPU share (${size} GB)`;
  return device.share === null ? kind : `${device.share} · ${kind}`;
}

function Memory({ device }: { device: GpuDeviceCard }) {
  const { memory_used_bytes: used, memory_total_bytes: total } = device;
  return (
    <div className="flex flex-col gap-1">
      <div className="flex items-baseline justify-between gap-2">
        <span className="text-xs text-muted">Memory</span>
        <span className="font-mono text-sm font-medium tabular-nums text-ink">
          {share(used, total)}
        </span>
      </div>
      {used === null || total === null || total <= 0 ? null : (
        <Meter label="Memory" value={used} max={total} />
      )}
      {device.memory_reserved_bytes !== null && device.memory_reserved_bytes > 0 ? (
        <span className="text-xs text-muted">
          Includes {gibibytes(device.memory_reserved_bytes)} kept by the driver
        </span>
      ) : null}
    </div>
  );
}

function Figure({
  label,
  value,
  children,
}: {
  label: string;
  value: string;
  children?: ReactNode;
}) {
  return (
    <div className="flex min-w-0 flex-col gap-1">
      <dt className="text-xs text-muted">{label}</dt>
      <dd className="m-0 text-base font-semibold text-ink">{value}</dd>
      {children === undefined || children === null ? null : <dd className="m-0">{children}</dd>}
    </div>
  );
}

function DeviceCard({ device }: { device: GpuDeviceCard }) {
  const title = deviceTitle(device);
  const use = uses[device.use];
  return (
    <article
      aria-label={title}
      className="flex flex-col gap-3 rounded-box border border-line bg-bg p-4"
    >
      <header className="flex flex-col gap-1">
        <div className="flex items-center justify-between gap-2">
          <h3 className="font-mono text-sm font-semibold text-ink">{title}</h3>
          <Pill tone={use.tone}>{use.label}</Pill>
        </div>
        <p className="text-xs text-muted">
          {shareLabel(device)}
          {device.product === null ? "" : ` · ${device.product}`}
        </p>
      </header>
      <div className="flex flex-col gap-0.5">
        <span className="text-xs text-muted">Used by</span>
        <span className="text-sm font-semibold text-ink">{device.use_label}</span>
        {device.pods.map((pod) => (
          <span key={`${pod.namespace}/${pod.pod}`} className="font-mono text-xs text-muted">
            {pod.namespace}/{pod.pod}
          </span>
        ))}
      </div>
      <Memory device={device} />
      {looksPreallocated(device) ? (
        <p className="rounded-box bg-info-bg px-3 py-2 text-xs text-info">
          The model server reserves most of this memory when it starts, so a full bar does not
          mean heavy use. Activity shows the real load.
        </p>
      ) : null}
      <dl className="m-0 grid grid-cols-3 gap-3 border-t border-line pt-3">
        <Figure label="Activity" value={reading(device.activity_percent, percent)}>
          {device.activity_percent === null ? null : (
            <Meter label="Activity" value={device.activity_percent} max={100} />
          )}
        </Figure>
        <Figure label="Temperature" value={reading(device.temperature_celsius, celsius)} />
        <Figure label="Power" value={reading(device.power_watts, watts)} />
      </dl>
    </article>
  );
}

function Devices({ overview }: { overview: MonitoringOverview }) {
  if (overview.devices.length === 0) {
    return (
      <EmptyState
        title="No GPUs were found"
        detail={
          overview.problem === null
            ? "Prometheus has no GPU readings yet. Check that the NVIDIA DCGM exporter runs on the GPU nodes, or ask IT to list the GPUs in the server configuration file (ask IT to change it)."
            : "The GPU readings could not be read; the note at the top of the page says why."
        }
      />
    );
  }
  return (
    <div className="grid grid-cols-[repeat(auto-fit,minmax(340px,1fr))] gap-4">
      {overview.devices.map((device) => (
        <DeviceCard key={deviceTitle(device)} device={device} />
      ))}
    </div>
  );
}

export function DevicesSection() {
  const { data } = useQuery(overviewQuery);
  if (data === undefined) {
    return null;
  }
  return (
    <Panel title="GPUs and GPU shares">
      <Devices overview={data} />
    </Panel>
  );
}
