import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { EmptyState } from '../../ui/states';
import { useToasts } from '../../ui/toasts';
import { boardKey, boardQuery, deleteJob, isOpenNow, resumeJob, stopJob, type Job, type JobState, type Window } from './api';
import { JobTable } from './JobTable';
import { span, WindowStatePill } from './labels';

const order: Record<JobState, number> = { running: 0, waiting: 1, failed: 2, stopped: 3, succeeded: 4 };

function byUrgency(jobs: readonly Job[]) {
  return [...jobs].sort(
    (one, other) => order[one.state] - order[other.state] || (one.position ?? 0) - (other.position ?? 0),
  );
}

function standing(jobs: readonly Job[]) {
  const running = jobs.filter((job) => job.state === 'running').length;
  const waiting = jobs.filter((job) => job.state === 'waiting').length;
  return running + waiting === 0
    ? 'Nothing is running or waiting.'
    : `${String(running)} running, ${String(waiting)} waiting.`;
}

function ClusterNotice() {
  return (
    <p role="status" className="rounded-box bg-warn-bg px-4 py-3 text-sm text-warn">
      The cluster did not answer, so the states shown are the last ones recorded. They update once the cluster answers
      again.
    </p>
  );
}

function Windows({ windows }: { windows: readonly Window[] }) {
  return (
    <Panel
      title="Whole-GPU time"
      description="For jobs that need more than one GPU share. Once approved, you can queue them while the time is open, at night or at the weekend."
      actions={<ButtonLink to="/experiments/whole-gpu">Ask for whole-GPU time</ButtonLink>}
    >
      {windows.length === 0 ? (
        <p className="text-sm text-muted">You have not asked for any yet.</p>
      ) : (
        <ul aria-label="Your whole-GPU time" className="flex flex-col divide-y divide-line/70">
          {windows.map((window) => (
            <li key={window.id} className="flex flex-wrap items-center justify-between gap-x-6 gap-y-2 py-3.5 last:pb-0">
              <div className="flex flex-col gap-0.5 text-sm">
                <span className="font-medium text-ink">{span(window.starts_at, window.ends_at)}</span>
                <span className="text-muted">{`${String(window.gpu_shares)} GPU shares`}</span>
              </div>
              {isOpenNow(window) ? <Pill tone="ok">Open now</Pill> : <WindowStatePill state={window.state} />}
            </li>
          ))}
        </ul>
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
        subtitle="Each job starts when a GPU share is free. It uses your GPU time and needs no booking."
        actions={
          <ButtonLink to="/experiments/new" variant="primary">
            Queue a training job
          </ButtonLink>
        }
      />
      <QueryStatus query={board} loading="Loading your training jobs" failure="Your training jobs could not be loaded">
        {({ jobs, windows, cluster_reachable }) => (
          <div className="flex flex-col gap-8">
            {cluster_reachable ? null : <ClusterNotice />}
            {jobs.length === 0 ? (
              <EmptyState
                title="No training jobs yet"
                detail="Queue a job with the command that starts your training. It can continue from its checkpoints after a stop."
                action={<ButtonLink to="/experiments/new">Queue a training job</ButtonLink>}
              />
            ) : (
              <section aria-label="Your jobs" className="flex flex-col gap-3">
                <p className="text-sm text-muted">{standing(jobs)}</p>
                <JobTable
                  jobs={byUrgency(jobs)}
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
              </section>
            )}
            <Windows windows={windows} />
          </div>
        )}
      </QueryStatus>
    </>
  );
}
