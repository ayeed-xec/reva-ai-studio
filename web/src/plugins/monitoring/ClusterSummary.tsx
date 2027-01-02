import { useQuery } from "@tanstack/react-query";
import { QueryStatus } from "../../shell/QueryStatus";
import { Kpi, KpiRow } from "../../ui/Kpi";
import { overviewQuery, servingBoardQuery, type MonitoringOverview } from "./api";
import { noData, percent, reading, share } from "./format";
import { ProblemNotice } from "./ProblemNotice";
import { waitingLine } from "./ServingPanel";

function gauge(used: number | null, total: number | null) {
  return used === null || total === null || total <= 0 ? undefined : { value: used, max: total };
}

function portion(used: number | null, total: number | null) {
  return used === null || total === null || total <= 0 ? noData : percent((used / total) * 100);
}

function amount(used: number | null, total: number | null, note: string) {
  return used === null || total === null
    ? `${note.charAt(0).toUpperCase()}${note.slice(1)}`
    : `${share(used, total)}, ${note}`;
}

function Notes({ notes }: { notes: readonly string[] }) {
  if (notes.length === 0) {
    return null;
  }
  return (
    <ul aria-label="Missing data" className="m-0 flex list-none flex-col gap-1 p-0">
      {notes.map((note) => (
        <li key={note} className="text-sm text-muted">
          {note}
        </li>
      ))}
    </ul>
  );
}

function nothingRead({ summary }: MonitoringOverview) {
  return (
    summary.devices_total === 0 &&
    summary.gpu_memory_used_bytes === null &&
    summary.gpu_node_memory_used_bytes === null &&
    summary.cpu_busy_percent === null
  );
}

function RequestsWaiting() {
  const serving = useQuery(servingBoardQuery);
  const line = waitingLine(serving.data?.models ?? []);
  if (line === null) {
    return null;
  }
  return (
    <p role="status" className="rounded-box bg-warn-bg px-4 py-3 text-sm text-warn">
      {line}
    </p>
  );
}

function Summary({ overview }: { overview: MonitoringOverview }) {
  const { summary } = overview;
  const free = summary.devices_total - summary.devices_in_use;
  return (
    <div className="flex flex-col gap-4">
      <ProblemNotice problem={overview.problem} />
      {nothingRead(overview) ? null : (
        <KpiRow>
          <Kpi
            label="GPUs and shares in use"
            value={`${String(summary.devices_in_use)} of ${String(summary.devices_total)}`}
            progress={gauge(summary.devices_in_use, summary.devices_total)}
            detail={free === 1 ? "1 is free" : `${String(free)} are free`}
          />
          <Kpi
            label="GPU memory in use"
            value={portion(summary.gpu_memory_used_bytes, summary.gpu_memory_total_bytes)}
            progress={gauge(summary.gpu_memory_used_bytes, summary.gpu_memory_total_bytes)}
            detail={amount(
                summary.gpu_memory_used_bytes,
                summary.gpu_memory_total_bytes,
                "including memory reserved by model servers",
              )}
          />
          <Kpi
            label="Memory on GPU nodes"
            value={portion(summary.gpu_node_memory_used_bytes, summary.gpu_node_memory_total_bytes)}
            progress={gauge(
              summary.gpu_node_memory_used_bytes,
              summary.gpu_node_memory_total_bytes,
            )}
            detail={amount(
                summary.gpu_node_memory_used_bytes,
                summary.gpu_node_memory_total_bytes,
                "system memory of the GPU servers",
              )}
          />
          <Kpi
            label="CPU busy"
            value={reading(summary.cpu_busy_percent, percent)}
            progress={gauge(summary.cpu_busy_percent, 100)}
            detail="All nodes, last 5 minutes"
          />
        </KpiRow>
      )}
      <RequestsWaiting />
      <Notes notes={overview.notes} />
    </div>
  );
}

export function ClusterSummary() {
  const overview = useQuery(overviewQuery);
  return (
    <section aria-label="Cluster at a glance">
      <QueryStatus
        query={overview}
        loading="Reading the cluster metrics"
        failure="The cluster metrics could not be read"
      >
        {(data) => <Summary overview={data} />}
      </QueryStatus>
    </section>
  );
}
