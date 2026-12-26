import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { useToasts } from '../../ui/toasts';
import { boardKey, boardQuery, deleteJob, resumeJob, stopJob, type Job, type Window } from './api';
import { JobTable } from './JobTable';
import { span, WindowStatePill } from './labels';

function ClusterNotice() {
  return (
    <p role="status" className="rounded-box border border-line bg-warn-bg px-3 py-2 text-sm text-warn">
      The cluster did not answer, so the states shown are the last ones recorded. They update once the cluster answers
      again.
    </p>
  );
}

function Windows({ windows }: { windows: readonly Window[] }) {
  return (
    <Panel
      title="Whole-GPU time"
      actions={<ButtonLink to="/experiments/whole-gpu">Ask for whole-GPU time</ButtonLink>}
    >
      {windows.length === 0 ? (
        <p className="text-sm text-muted">
          A job that needs more than one GPU share runs in whole-GPU time, at night or at the weekend, that an administrator approves. You have
          none yet.
        </p>
      ) : (
        <Table
          caption="Your whole-GPU time"
          rows={windows}
          rowKey={(window) => window.id}
          columns={[
            { header: 'When', cell: (window) => span(window.starts_at, window.ends_at) },
            { header: 'GPU shares', cell: (window) => String(window.gpu_shares) },
            { header: 'Decision', cell: (window) => <WindowStatePill state={window.state} /> },
          ]}
        />
      )}
    </Panel>
  );
}

export default function ExperimentsPage() {
  const board = useQuery(boardQuery);
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const refresh = () => queryClient.invalidateQueries({ queryKey: boardKey });
  const stop = useMutation({
    mutationFn: (job: Job) => stopJob(job.id),
    onSuccess: async (_, job) => {
      show(`Stopped ${job.name}. Its checkpoints are kept; press Resume to continue.`, 'ok');
      await refresh();
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });
  const resume = useMutation({
    mutationFn: (job: Job) => resumeJob(job.id),
    onSuccess: async (_, job) => {
      show(`${job.name} is back in the queue and continues from its last checkpoint.`, 'ok');
      await refresh();
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });
  const remove = useMutation({
    mutationFn: (job: Job) => deleteJob(job.id),
    onSuccess: async (_, job) => {
      show(`${job.name} was removed from your list. Its checkpoints are still in its folder.`, 'ok');
      await refresh();
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });

  return (
    <>
      <PageHead
        title="Training jobs"
        subtitle="Queue a training job and it starts when a GPU share is free. It uses your GPU time but needs no booking; a stopped job continues from its last checkpoint."
        actions={
          <ButtonLink to="/experiments/new" variant="primary">
            Queue a training job
          </ButtonLink>
        }
      />
      <QueryStatus query={board} loading="Loading your training jobs" failure="Your training jobs could not be loaded">
        {({ jobs, windows, cluster_reachable }) => (
          <div className="flex flex-col gap-4">
            {cluster_reachable ? null : <ClusterNotice />}
            {jobs.length === 0 ? (
              <EmptyState
                title="No training jobs yet"
                detail="Queue a training job with your command. It waits for a free GPU share, runs, and saves checkpoints so it can continue after a stop."
                action={
                  <ButtonLink to="/experiments/new" variant="primary">
                    Queue a training job
                  </ButtonLink>
                }
              />
            ) : (
              <JobTable
                jobs={jobs}
                busy={stop.isPending || resume.isPending || remove.isPending}
                onStop={(job) => {
                  stop.mutate(job);
                }}
                onResume={(job) => {
                  resume.mutate(job);
                }}
                onDelete={(job) => {
                  remove.mutate(job);
                }}
              />
            )}
            <Windows windows={windows} />
          </div>
        )}
      </QueryStatus>
    </>
  );
}
