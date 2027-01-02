import { useQuery } from "@tanstack/react-query";
import { QueryStatus } from "../../shell/QueryStatus";
import { Panel } from "../../ui/Panel";
import { Table, type Column } from "../../ui/Table";
import { overviewQuery, servingBoardQuery, type ServingBoard, type ServingCard } from "./api";
import { reading, requests, seconds, tokensPerSecond } from "./format";
import { Padded, ProblemNotice } from "./ProblemNotice";

const tiers: Record<ServingCard["tier"], string> = {
  student: "Student",
  researcher: "Researcher",
};

const columns: readonly Column<ServingCard>[] = [
  { header: "Model", cell: (model) => <span className="font-mono">{model.model}</span> },
  { header: "Router", cell: (model) => tiers[model.tier] },
  {
    header: "Being answered now",
    numeric: true,
    cell: (model) => reading(model.requests_running, requests),
  },
  {
    header: "Waiting",
    numeric: true,
    cell: (model) => reading(model.requests_waiting, requests),
  },
  {
    header: "Time to first word, typical (p50)",
    numeric: true,
    cell: (model) => reading(model.first_token_p50_seconds, seconds),
  },
  {
    header: "Time to first word, slow (p95)",
    numeric: true,
    cell: (model) => reading(model.first_token_p95_seconds, seconds),
  },
  {
    header: "Whole answer, slow (p95)",
    numeric: true,
    cell: (model) => reading(model.request_p95_seconds, seconds),
  },
  {
    header: "Speed",
    numeric: true,
    cell: (model) => reading(model.tokens_per_second, tokensPerSecond),
  },
];

export const servingNotCollected =
  "Serving metrics are not collected yet: the inference pods are not scraped by Prometheus, so latency and queue depth have no data.";

function Serving({ board, collected }: { board: ServingBoard; collected: boolean }) {
  return (
    <div className="flex flex-col gap-3">
      <Padded>
        <ProblemNotice problem={board.problem ?? (collected ? null : servingNotCollected)} />
      </Padded>
      {board.models.length === 0 ? (
        board.problem === null ? (
          <p className="px-6 pb-4 text-sm text-muted">The model routers list no chat models.</p>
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

export function waitingLine(models: readonly ServingCard[]) {
  const waiting = models.filter((model) => (model.requests_waiting ?? 0) >= 1);
  if (waiting.length === 0) {
    return null;
  }
  const each = waiting.map((model) => {
    const count = requests(model.requests_waiting ?? 0);
    return `${count} ${count === "1" ? "request" : "requests"} for ${model.model}`;
  });
  return `Waiting for a model to answer: ${each.join(", ")}.`;
}

export function ServingPanel() {
  const board = useQuery(servingBoardQuery);
  const overview = useQuery(overviewQuery);
  const collected = overview.data?.serving_collected ?? true;
  return (
    <Panel title="Model serving latency and queue" flush>
      <QueryStatus
        query={board}
        loading="Reading the serving metrics"
        failure="The serving metrics could not be read"
      >
        {(data) => <Serving board={data} collected={collected} />}
      </QueryStatus>
    </Panel>
  );
}
