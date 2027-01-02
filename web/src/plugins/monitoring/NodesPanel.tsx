import { useQuery } from "@tanstack/react-query";
import { Meter } from "../../ui/Meter";
import { Panel } from "../../ui/Panel";
import { Table, type Column } from "../../ui/Table";
import { overviewQuery, type MonitoringOverview, type NodeCard } from "./api";
import { gibibytes, percent, reading, share } from "./format";

const columns: readonly Column<NodeCard>[] = [
  { header: "Node", cell: (node) => <span className="font-mono">{node.node}</span> },
  { header: "Role", cell: (node) => (node.has_gpus ? "GPU node" : "Other") },
  {
    header: "Memory used",
    cell: (node) => (
      <div className="flex min-w-40 flex-col gap-1">
        <span className="font-mono tabular-nums">
          {share(node.memory_used_bytes, node.memory_total_bytes)}
        </span>
        {node.memory_used_bytes === null || node.memory_total_bytes === null ? null : (
          <Meter
            label={`Memory on ${node.node}`}
            value={node.memory_used_bytes}
            max={node.memory_total_bytes}
          />
        )}
      </div>
    ),
  },
  {
    header: "CPU busy",
    numeric: true,
    cell: (node) =>
      node.cpu_count === null
        ? reading(node.cpu_busy_percent, percent)
        : `${reading(node.cpu_busy_percent, percent)} of ${String(node.cpu_count)} CPUs`,
  },
  {
    header: "Largest pods by memory",
    cell: (node) =>
      node.top_pods.length === 0 ? (
        <span className="text-muted">No pod readings</span>
      ) : (
        <ol className="m-0 flex list-none flex-col gap-0.5 p-0">
          {node.top_pods.map((pod) => (
            <li key={`${pod.namespace}/${pod.pod}`} className="flex justify-between gap-3">
              <span className="min-w-0 font-mono text-xs break-all">
                {pod.namespace}/{pod.pod}
              </span>
              <span className="font-mono text-xs tabular-nums">{gibibytes(pod.memory_bytes)}</span>
            </li>
          ))}
        </ol>
      ),
  },
];

function Nodes({ overview }: { overview: MonitoringOverview }) {
  if (overview.nodes.length === 0) {
    return (
      <p className="px-6 pb-4 text-sm text-muted">
        The metrics service has no node readings, so memory and CPU per node are not known.
      </p>
    );
  }
  const ordered = [...overview.nodes].sort(
    (left, right) => Number(right.has_gpus) - Number(left.has_gpus),
  );
  return (
    <Table
      caption="Memory, CPU and the largest pods on each node"
      columns={columns}
      rows={ordered}
      rowKey={(node) => node.node}
    />
  );
}

export function NodesPanel() {
  const { data } = useQuery(overviewQuery);
  if (data === undefined) {
    return null;
  }
  return (
    <Panel title="Nodes" flush>
      <Nodes overview={data} />
    </Panel>
  );
}
