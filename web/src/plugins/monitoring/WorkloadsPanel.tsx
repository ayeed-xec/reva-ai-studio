import { useQuery } from "@tanstack/react-query";
import { QueryStatus } from "../../shell/QueryStatus";
import { Panel } from "../../ui/Panel";
import { Pill, type PillTone } from "../../ui/Pill";
import { Table, type Column } from "../../ui/Table";
import { workloadBoardQuery, type WorkloadBoard, type WorkloadCard } from "./api";
import { Padded, ProblemNotice } from "./ProblemNotice";

const phases: Record<WorkloadCard["phase"], { label: string; tone: PillTone }> = {
  pending: { label: "Starting", tone: "info" },
  running: { label: "Running", tone: "ok" },
  succeeded: { label: "Finished", tone: "neutral" },
  failed: { label: "Failed", tone: "err" },
  terminating: { label: "Stopping", tone: "warn" },
};

function gpuRequest(workload: WorkloadCard) {
  if (workload.gpu_resource === null || workload.gpu_count === null) {
    return "No GPU";
  }
  return `${String(workload.gpu_count)} × ${workload.gpu_resource}`;
}

const columns: readonly Column<WorkloadCard>[] = [
  { header: "Node", cell: (workload) => workload.node ?? "Not scheduled" },
  { header: "GPU requested", cell: gpuRequest },
  { header: "Booking", cell: (workload) => <span className="font-mono">{workload.booking}</span> },
  {
    header: "Person",
    cell: (workload) =>
      workload.user === null ? "Not labelled" : <span className="font-mono">{workload.user}</span>,
  },
  {
    header: "Workload",
    cell: (workload) => (
      <span className="font-mono">
        {workload.namespace}/{workload.name}
      </span>
    ),
  },
  {
    header: "State",
    cell: (workload) => (
      <span className="flex flex-col items-start gap-0.5">
        <Pill tone={phases[workload.phase].tone}>{phases[workload.phase].label}</Pill>
        {workload.failure === null ? null : (
          <span className="text-xs text-muted">{workload.failure}</span>
        )}
      </span>
    ),
  },
];

function Workloads({ board }: { board: WorkloadBoard }) {
  return (
    <div className="flex flex-col gap-3">
      <Padded>
        <ProblemNotice problem={board.problem} />
      </Padded>
      {board.workloads.length === 0 ? (
        board.problem === null ? (
          <p className="px-6 pb-4 text-sm text-muted">No REVA AI Studio workloads are on the GPU nodes.</p>
        ) : null
      ) : (
        <Table
          caption="Workloads on the GPU nodes"
          columns={columns}
          rows={board.workloads}
          rowKey={(workload) => `${workload.namespace}/${workload.name}`}
        />
      )}
    </div>
  );
}

export function WorkloadsPanel() {
  const board = useQuery(workloadBoardQuery);
  return (
    <Panel title="Workloads on the GPUs" flush>
      <QueryStatus
        query={board}
        loading="Listing the workloads on the GPU nodes"
        failure="The workloads could not be listed"
      >
        {(data) => <Workloads board={data} />}
      </QueryStatus>
    </Panel>
  );
}
