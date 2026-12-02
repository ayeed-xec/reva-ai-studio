import { useQuery } from "@tanstack/react-query";
import { QueryStatus } from "../../shell/QueryStatus";
import { Panel } from "../../ui/Panel";
import { Table, type Column } from "../../ui/Table";
import { servingBoardQuery, type ServingBoard, type ServingCard } from "./api";
import { reading, requests, seconds } from "./format";
import { ProblemNotice } from "./ProblemNotice";

const tiers: Record<ServingCard["tier"], string> = {
  student: "Student",
  researcher: "Researcher",
};

const columns: readonly Column<ServingCard>[] = [
  { header: "Model", cell: (model) => <span className="font-mono">{model.model}</span> },
  { header: "Router", cell: (model) => tiers[model.tier] },
  {
    header: "Time to first token, p95",
    numeric: true,
    cell: (model) => reading(model.first_token_p95_seconds, seconds),
  },
  {
    header: "Requests running",
    numeric: true,
    cell: (model) => reading(model.requests_running, requests),
  },
  {
    header: "Requests waiting",
    numeric: true,
    cell: (model) => reading(model.requests_waiting, requests),
  },
];

function Serving({ board }: { board: ServingBoard }) {
  return (
    <div className="flex flex-col gap-3">
      <ProblemNotice problem={board.problem} />
      {board.models.length === 0 ? (
        board.problem === null ? (
          <p className="text-sm text-muted">The model routers list no chat models.</p>
        ) : null
      ) : (
        <Table
          caption="Latency and queue depth per model"
          columns={columns}
          rows={board.models}
          rowKey={(model) => `${model.tier}/${model.model}`}
        />
      )}
    </div>
  );
}

export function ServingPanel() {
  const board = useQuery(servingBoardQuery);
  return (
    <Panel title="Model serving latency and queue">
      <QueryStatus
        query={board}
        loading="Reading the serving metrics"
        failure="The serving metrics could not be read"
      >
        {(data) => <Serving board={data} />}
      </QueryStatus>
    </Panel>
  );
}
