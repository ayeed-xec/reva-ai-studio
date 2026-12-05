import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { Kpi, KpiRow } from '../../ui/Kpi';
import { Panel } from '../../ui/Panel';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { priorities, priorityLabels, queueQuery, usageQuery, type ClassUsage, type GatewayUsage } from './api';

const chatApart =
  'Questions asked on the Chat page have no class and no class limits, so they are counted on their own line. The total includes them.';

interface UsageRow {
  key: string;
  label: string;
  requests: number;
  refused: number;
  clamped: number | null;
  cut_short: number;
  completion_tokens: number;
  p95_queue_wait_ms: number | null;
  p95_first_token_ms: number | null;
}

function rowsOf(report: GatewayUsage): UsageRow[] {
  const classes: UsageRow[] = report.classes.map((row: ClassUsage) => ({
    key: row.priority,
    label: priorityLabels[row.priority],
    requests: row.requests,
    refused: row.refused,
    clamped: row.clamped,
    cut_short: row.cut_short,
    completion_tokens: row.completion_tokens,
    p95_queue_wait_ms: row.p95_queue_wait_ms,
    p95_first_token_ms: row.p95_first_token_ms,
  }));
  const chat: UsageRow = {
    key: 'chat',
    label: 'Chat (no class)',
    requests: report.chat.requests,
    refused: report.chat.refused,
    clamped: null,
    cut_short: report.chat.cut_short,
    completion_tokens: report.chat.completion_tokens,
    p95_queue_wait_ms: null,
    p95_first_token_ms: null,
  };
  const counted = [...classes, chat];
  const sum = (pick: (row: UsageRow) => number) => counted.reduce((total, row) => total + pick(row), 0);
  return [
    ...counted,
    {
      key: 'total',
      label: 'Total',
      requests: sum((row) => row.requests),
      refused: sum((row) => row.refused),
      clamped: sum((row) => row.clamped ?? 0),
      cut_short: sum((row) => row.cut_short),
      completion_tokens: sum((row) => row.completion_tokens),
      p95_queue_wait_ms: null,
      p95_first_token_ms: null,
    },
  ];
}

function countOrDash(value: number | null) {
  return value ?? '–';
}

function seconds(milliseconds: number | null) {
  return milliseconds === null ? 'No data' : `${(milliseconds / 1000).toFixed(1)} s`;
}

export function QueuePanel() {
  const queue = useQuery(queueQuery);
  return (
    <Panel title="Right now: playground and lab calls only">
      <QueryStatus query={queue} loading="Loading the queue" failure="The queue could not be read">
        {(snapshot) => (
          <div className="flex flex-col gap-4">
            <KpiRow>
              <Kpi
                label="In flight"
                value={`${String(snapshot.in_flight)} of ${String(snapshot.capacity)}`}
                progress={{ value: snapshot.in_flight, max: Math.max(snapshot.capacity, 1) }}
              />
              <Kpi
                label="Waiting"
                value={String(priorities.reduce((sum, priority) => sum + snapshot.classes[priority].waiting, 0))}
              />
            </KpiRow>
            <Table
              caption="Requests by class right now"
              rows={priorities}
              rowKey={(priority) => priority}
              columns={[
                { header: 'Class', cell: (priority) => priorityLabels[priority] },
                { header: 'In flight', numeric: true, cell: (priority) => snapshot.classes[priority].in_flight },
                { header: 'Waiting', numeric: true, cell: (priority) => snapshot.classes[priority].waiting },
                { header: 'Slots', numeric: true, cell: (priority) => snapshot.classes[priority].slots },
              ]}
            />
          </div>
        )}
      </QueryStatus>
    </Panel>
  );
}

export function UsagePanel() {
  const usage = useQuery(usageQuery);
  return (
    <Panel title="Last 24 hours">
      <p className="mb-3 text-sm text-muted">{chatApart}</p>
      <QueryStatus query={usage} loading="Loading the usage" failure="The usage could not be read">
        {(report) =>
          report.classes.length === 0 && report.chat.requests === 0 ? (
            <EmptyState
              title="Nobody asked the class model in the last 24 hours"
              detail="Usage appears here once people use the chat, the playground, call the model from a lab or use an access key."
            />
          ) : (
            <Table<UsageRow>
              caption="Usage by class over the last 24 hours"
              rows={rowsOf(report)}
              rowKey={(row) => row.key}
              columns={[
                { header: 'Class', cell: (row) => (row.key === 'total' ? <strong>{row.label}</strong> : row.label) },
                { header: 'Requests', numeric: true, cell: (row) => row.requests },
                { header: 'Refused', numeric: true, cell: (row) => row.refused },
                { header: 'Clamped', numeric: true, cell: (row) => countOrDash(row.clamped) },
                { header: 'Cut short', numeric: true, cell: (row) => row.cut_short },
                { header: 'Tokens out', numeric: true, cell: (row) => row.completion_tokens },
                {
                  header: 'p95 queue wait',
                  numeric: true,
                  cell: (row) => (row.p95_queue_wait_ms === null ? '–' : seconds(row.p95_queue_wait_ms)),
                },
                {
                  header: 'p95 first text',
                  numeric: true,
                  cell: (row) => (row.key === 'chat' || row.key === 'total' ? '–' : seconds(row.p95_first_token_ms)),
                },
              ]}
            />
          )
        }
      </QueryStatus>
    </Panel>
  );
}
