import { useQuery } from '@tanstack/react-query';
import { Link } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button, ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { runOptionsQuery, runsQuery, type RunOptions, type RunSummary } from './api';
import { ClassStatus, LabWindowsPanel } from './ClassPanels';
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
            <div className="flex flex-col">
              <Link to={`/finetune/runs/${run.id}`} className="font-medium text-action">
                {run.name}
              </Link>
              {run.continued_from_name === null ? null : (
                <span className="text-xs text-muted">continued from {run.continued_from_name}</span>
              )}
            </div>
          ),
        },
        { header: 'Template', cell: (run) => templateLabels[run.template] },
        { header: 'Base model', cell: (run) => <span className="font-mono">{run.base_model}</span> },
        { header: 'State', cell: (run) => <RunStatePill state={run.state} /> },
        { header: 'Queued or started', cell: (run) => when(run.started_at) },
        { header: 'Finished', cell: (run) => (run.finished_at === null ? '—' : when(run.finished_at)) },
      ]}
    />
  );
}

function subtitle(options: RunOptions | undefined) {
  return options?.scope === 'research'
    ? 'LoRA and QLoRA runs inside your GPU bookings. Each run trains adapters for a base model and keeps its checkpoints.'
    : 'Train a small model on your own examples on the shared class GPU. No booking is needed: your run joins the class queue.';
}

function NotSetUp() {
  return (
    <EmptyState
      title="Class fine-tuning is not set up yet"
      detail="The class GPU is not open for fine-tuning on this server, so new runs cannot start. Ask the AI Lab administrators to turn it on."
    />
  );
}

export default function FinetunePage() {
  const runs = useQuery(runsQuery);
  const options = useQuery(runOptionsQuery);
  const choices = options.data;
  const notSetUp = choices?.scope === 'student' && choices.class === null;
  return (
    <>
      <PageHead
        title="Fine-tune a model"
        subtitle={subtitle(choices)}
        actions={
          notSetUp ? (
            <Button variant="primary" disabled>
              New run
            </Button>
          ) : (
            <ButtonLink to="/finetune/new" variant="primary">
              New run
            </ButtonLink>
          )
        }
      />
      <div className="flex flex-col gap-4">
        {notSetUp ? <NotSetUp /> : null}
        {choices === undefined || choices.class === null ? null : <ClassStatus options={choices.class} />}
        <QueryStatus query={runs} loading="Loading your fine-tune runs" failure="Your fine-tune runs could not be loaded">
          {({ runs: list, cluster_reachable }) => (
            <div className="flex flex-col gap-3">
              {cluster_reachable ? null : <ClusterNotice />}
              {list.length === 0 && notSetUp ? null : list.length === 0 ? (
                <EmptyState
                  title="No fine-tune runs yet"
                  detail={
                    choices?.scope === 'research'
                      ? 'Start a run inside one of your GPU bookings. Runs you start appear here with their state.'
                      : 'Upload a dataset and start a run. It waits in the class queue, then trains on a share of the class GPU.'
                  }
                />
              ) : (
                <RunTable runs={list} />
              )}
            </div>
          )}
        </QueryStatus>
        {choices?.can_open_lab_windows === true && choices.class !== null ? <LabWindowsPanel /> : null}
      </div>
    </>
  );
}
