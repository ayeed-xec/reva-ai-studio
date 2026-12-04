import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { Kpi, KpiRow } from '../../ui/Kpi';
import { Panel } from '../../ui/Panel';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { priorities, priorityLabels, queueQuery, usageQuery, type ClassUsage } from './api';

const notCounted =
  'Counts playground, lab and access-key calls only. Questions asked on the Chat page go straight to the class model, so they are not counted here and the gateway limits do not apply to them.';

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
    <Panel title="Last 24 hours: playground and lab calls only">
      <p className="mb-3 text-sm text-muted">{notCounted}</p>
      <QueryStatus query={usage} loading="Loading the usage" failure="The usage could not be read">
        {(report) =>
          report.classes.length === 0 ? (
            <EmptyState
              title="No playground or lab calls in the last 24 hours"
              detail="Usage appears here once people use the playground, call the model from a lab or use an access key."
            />
          ) : (
            <Table<ClassUsage>
              caption="Usage by class over the last 24 hours"
              rows={report.classes}
              rowKey={(row) => row.priority}
              columns={[
                { header: 'Class', cell: (row) => priorityLabels[row.priority] },
                { header: 'Requests', numeric: true, cell: (row) => row.requests },
                { header: 'Refused', numeric: true, cell: (row) => row.refused },
                { header: 'Clamped', numeric: true, cell: (row) => row.clamped },
                { header: 'Cut short', numeric: true, cell: (row) => row.cut_short },
                { header: 'Tokens out', numeric: true, cell: (row) => row.completion_tokens },
                { header: 'p95 queue wait', numeric: true, cell: (row) => seconds(row.p95_queue_wait_ms) },
                { header: 'p95 first text', numeric: true, cell: (row) => seconds(row.p95_first_token_ms) },
              ]}
            />
          )
        }
      </QueryStatus>
    </Panel>
  );
}
