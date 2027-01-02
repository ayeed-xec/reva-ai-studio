import { useQuery } from '@tanstack/react-query';
import { Link } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button, ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { isLive, runOptionsQuery, runsQuery, type RunOptions, type RunSummary } from './api';
import { ClassStatus, LabWindowsPanel } from './ClassPanels';
import { ClusterNotice, RunStatePill, templateLabels, when } from './RunState';

function liveFirst(runs: readonly RunSummary[]) {
  return [...runs].sort((one, other) => Number(isLive(other.state)) - Number(isLive(one.state)));
}

function RunTable({ runs }: { runs: readonly RunSummary[] }) {
  return (
    <Table
      caption="Fine-tune runs"
      rows={liveFirst(runs)}
      rowKey={(run) => run.id}
      columns={[
        {
          header: 'Run',
          cell: (run) => (
            <div className="flex flex-col gap-0.5">
              <Link to={`/finetune/runs/${run.id}`} className="font-medium text-ink no-underline hover:text-action">
                {run.name}
              </Link>
              {run.continued_from_name === null ? null : (
                <span className="text-xs text-muted">Continued from {run.continued_from_name}</span>
              )}
            </div>
          ),
        },
        { header: 'State', cell: (run) => <RunStatePill state={run.state} /> },
        { header: 'Base model', cell: (run) => <span className="font-mono text-xs break-all">{run.base_model}</span> },
        { header: 'Training', cell: (run) => templateLabels[run.template] },
        {
          header: 'Time',
          cell: (run) => (
            <div className="flex flex-col gap-0.5">
              <span className="whitespace-nowrap">
                {run.state === 'waiting' ? 'Queued' : 'Started'} {when(run.started_at)}
              </span>
              {run.finished_at === null ? null : (
                <span className="text-xs whitespace-nowrap text-muted">Finished {when(run.finished_at)}</span>
              )}
            </div>
          ),
        },
      ]}
    />
  );
}

function subtitle(options: RunOptions | undefined) {
  return options?.scope === 'research'
    ? 'Train a base model on your own data. Checkpoints are kept.'
    : 'Train a small model on your own examples. No booking is needed.';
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
      <div className="flex flex-col gap-8">
        {notSetUp ? <NotSetUp /> : null}
        {choices === undefined || choices.class === null ? null : <ClassStatus options={choices.class} />}
        <QueryStatus query={runs} loading="Loading your fine-tune runs" failure="Your fine-tune runs could not be loaded">
          {({ runs: list, cluster_reachable }) => (
            <div className="flex flex-col gap-5">
              {cluster_reachable ? null : <ClusterNotice />}
              {list.length === 0 && notSetUp ? null : list.length === 0 ? (
                <EmptyState
                  title="No fine-tune runs yet"
                  detail={
                    choices?.scope === 'research'
                      ? 'Each run appears here with its state and results.'
                      : 'Upload a dataset and start a run. It waits in the class queue, then trains on a share of the class GPU.'
                  }
                  action={<ButtonLink to="/finetune/new">Start your first run</ButtonLink>}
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
