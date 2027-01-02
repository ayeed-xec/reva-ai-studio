import { useQuery } from "@tanstack/react-query";
import { Meter } from "../../ui/Meter";
import { Panel } from "../../ui/Panel";
import { Pill, type PillTone } from "../../ui/Pill";
import { EmptyState } from "../../ui/states";
import { Table, type Column } from "../../ui/Table";
import { overviewQuery, type GpuDeviceCard, type MonitoringOverview } from "./api";
import { celsius, deviceTitle, noData, percent, reading, share } from "./format";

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
  return device.share === null ? kind : `${device.share}, ${kind}`;
}

function Memory({ device }: { device: GpuDeviceCard }) {
  const { memory_used_bytes: used, memory_total_bytes: total } = device;
  return (
    <div className="flex min-w-40 flex-col gap-1">
      <span className="font-mono tabular-nums">{share(used, total)}</span>
      {used === null || total === null || total <= 0 ? null : (
        <Meter label="Memory" value={used} max={total} />
      )}
      {looksPreallocated(device) ? (
        <span className="text-xs text-muted">
          The model server reserves most of this memory when it starts. A full bar does not mean heavy use.
        </span>
      ) : null}
    </div>
  );
}

const hotFrom = 85;

function Health({ celsiusNow }: { celsiusNow: number | null }) {
  if (celsiusNow === null) {
    return noData;
  }
  return celsiusNow >= hotFrom ? (
    <Pill tone="warn">{`Too hot, ${celsius(celsiusNow)}`}</Pill>
  ) : (
    <Pill tone="ok">{`OK, ${celsius(celsiusNow)}`}</Pill>
  );
}

const columns: readonly Column<GpuDeviceCard>[] = [
  {
    header: "GPU",
    cell: (device) => (
      <div className="flex flex-col gap-0.5">
        <span className="font-medium text-ink">{deviceTitle(device)}</span>
        <span className="text-xs text-muted">
          {shareLabel(device)}
          {device.product === null ? "" : `, ${device.product}`}
        </span>
      </div>
    ),
  },
  {
    header: "Status",
    cell: (device) => <Pill tone={uses[device.use].tone}>{uses[device.use].label}</Pill>,
  },
  {
    header: "Used for",
    cell: (device) => (device.use === "free" ? "Nothing" : device.use_label),
  },
  { header: "Memory", cell: (device) => <Memory device={device} /> },
  {
    header: "Activity",
    numeric: true,
    cell: (device) => reading(device.activity_percent, percent),
  },
  { header: "Health", cell: (device) => <Health celsiusNow={device.temperature_celsius} /> },
];

function Devices({ overview }: { overview: MonitoringOverview }) {
  if (overview.devices.length === 0) {
    return (
      <EmptyState
        title="No GPUs were found"
        detail={
          overview.problem === null
            ? "The metrics service has no GPU readings yet. Ask IT to check that the NVIDIA DCGM exporter runs on the GPU nodes, or to list the GPUs in the server configuration file."
            : "The GPU readings could not be read; the note at the top of the page says why."
        }
      />
    );
  }
  return (
    <Table
      caption="What each GPU is doing now"
      columns={columns}
      rows={overview.devices}
      rowKey={deviceTitle}
    />
  );
}

export function DevicesSection() {
  const { data } = useQuery(overviewQuery);
  if (data === undefined) {
    return null;
  }
  if (data.devices.length === 0) {
    return <Devices overview={data} />;
  }
  return (
    <Panel title="GPUs and GPU shares" flush>
      <Devices overview={data} />
    </Panel>
  );
}
