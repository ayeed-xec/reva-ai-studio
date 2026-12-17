import { useQuery } from "@tanstack/react-query";
import { QueryStatus } from "../../shell/QueryStatus";
import { Kpi, KpiRow } from "../../ui/Kpi";
import { Panel } from "../../ui/Panel";
import { overviewQuery, servingBoardQuery, type MonitoringOverview } from "./api";
import { clockTime, percent, reading, share } from "./format";
import { ProblemNotice } from "./ProblemNotice";
import { waitingLine } from "./ServingPanel";

function gauge(used: number | null, total: number | null) {
  return used === null || total === null || total <= 0 ? undefined : { value: used, max: total };
}

function Notes({ notes }: { notes: readonly string[] }) {
  if (notes.length === 0) {
    return null;
  }
  return (
    <ul aria-label="Missing data" className="m-0 flex list-none flex-col gap-1 p-0">
      {notes.map((note) => (
        <li key={note} className="rounded-box bg-info-bg px-3 py-2 text-sm text-info">
          {note}
        </li>
      ))}
    </ul>
  );
}

function RequestsWaiting() {
  const serving = useQuery(servingBoardQuery);
  const line = waitingLine(serving.data?.models ?? []);
  if (line === null) {
    return null;
  }
  return (
    <p role="status" className="rounded-box bg-warn-bg px-3 py-2 text-sm text-warn">
      {line}
    </p>
  );
}

function Summary({ overview }: { overview: MonitoringOverview }) {
  const { summary } = overview;
  const free = summary.devices_total - summary.devices_in_use;
  return (
    <div className="flex flex-col gap-3">
      <ProblemNotice problem={overview.problem} />
      <KpiRow>
        <Kpi
          label="GPU memory in use"
          value={share(summary.gpu_memory_used_bytes, summary.gpu_memory_total_bytes)}
          progress={gauge(summary.gpu_memory_used_bytes, summary.gpu_memory_total_bytes)}
          detail="Counts memory model servers reserve up front"
        />
        <Kpi
          label="Memory on GPU nodes"
          value={share(summary.gpu_node_memory_used_bytes, summary.gpu_node_memory_total_bytes)}
          progress={gauge(
            summary.gpu_node_memory_used_bytes,
            summary.gpu_node_memory_total_bytes,
          )}
          detail="System RAM on the nodes that have GPUs"
        />
        <Kpi
          label="GPUs and shares in use"
          value={`${String(summary.devices_in_use)} of ${String(summary.devices_total)}`}
          progress={gauge(summary.devices_in_use, summary.devices_total)}
          detail={free === 1 ? "1 is free" : `${String(free)} are free`}
        />
        <Kpi
          label="CPU busy"
          value={reading(summary.cpu_busy_percent, percent)}
          progress={gauge(summary.cpu_busy_percent, 100)}
          detail="All nodes, last 5 minutes"
        />
      </KpiRow>
      <RequestsWaiting />
      <Notes notes={overview.notes} />
      <p className="text-xs text-muted">Read at {clockTime(overview.read_at)}</p>
    </div>
  );
}

export function ClusterSummary() {
  const overview = useQuery(overviewQuery);
  return (
    <Panel title="Cluster at a glance">
      <QueryStatus
        query={overview}
        loading="Reading the cluster metrics"
        failure="The cluster metrics could not be read"
      >
        {(data) => <Summary overview={data} />}
      </QueryStatus>
    </Panel>
  );
}
