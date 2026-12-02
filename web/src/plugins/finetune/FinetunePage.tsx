import { useQuery } from '@tanstack/react-query';
import { Link } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { runsQuery, type RunSummary } from './api';
import { ClusterNotice, RunStatePill, templateLabels, when } from './RunState';

function RunTable({ runs }: { runs: readonly RunSummary[] }) {
  return (
    <Table
      caption="Fine-tune runs"
      rows={runs}
      rowKey={(run) => run.id}
      columns={[
        {
          header: 'Run',
          cell: (run) => (
            <Link to={`/finetune/runs/${run.id}`} className="font-medium text-action">
              {run.name}
            </Link>
          ),
        },
        { header: 'Template', cell: (run) => templateLabels[run.template] },
        { header: 'Base model', cell: (run) => <span className="font-mono">{run.base_model}</span> },
        { header: 'State', cell: (run) => <RunStatePill state={run.state} /> },
        { header: 'Started', cell: (run) => when(run.started_at) },
        { header: 'Finished', cell: (run) => (run.finished_at === null ? '—' : when(run.finished_at)) },
      ]}
    />
  );
}

export default function FinetunePage() {
  const runs = useQuery(runsQuery);
  return (
    <>
      <PageHead
        title="Fine-tune"
        subtitle="LoRA and QLoRA runs inside your GPU bookings. Each run trains adapters for a base model and keeps its checkpoints."
        actions={
          <ButtonLink to="/finetune/new" variant="primary">
            New run
          </ButtonLink>
        }
      />
      <QueryStatus query={runs} loading="Loading your fine-tune runs" failure="Your fine-tune runs could not be loaded">
        {({ runs: list, cluster_reachable }) => (
          <div className="flex flex-col gap-3">
            {cluster_reachable ? null : <ClusterNotice />}
            {list.length === 0 ? (
              <EmptyState
                title="No fine-tune runs yet"
                detail="Start a run inside one of your GPU bookings. Runs you start appear here with their state."
              />
            ) : (
              <RunTable runs={list} />
            )}
          </div>
        )}
      </QueryStatus>
    </>
  );
}
