import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { formatDateTime } from '../../ui/formatDate';
import { EmptyState } from '../../ui/states';
import { waitingQuery, type WaitingList } from './api';

function shares(count: number) {
  return count === 1 ? '1 GPU share' : `${String(count)} GPU shares`;
}

function poolSummary(list: WaitingList) {
  if (list.free_shares === null || list.booked_shares === null) {
    return 'The cluster did not answer, so free GPU shares could not be counted. Jobs stay in line and start when it answers.';
  }
  const booked =
    list.booked_shares === 0
      ? 'None are held for booked GPU sessions right now.'
      : `${shares(list.booked_shares)} ${list.booked_shares === 1 ? 'is' : 'are'} held for booked GPU sessions that are due now.`;
  return `${shares(list.free_shares)} free for training jobs. ${booked}`;
}

export default function WaitingJobsPage() {
  const waiting = useQuery(waitingQuery);

  return (
    <>
      <PageHead
        title="Training queue"
        subtitle="Jobs start in the order they were queued. GPU shares that are booked or used by research models are never given to a waiting job."
      />
      <QueryStatus query={waiting} loading="Loading the waiting jobs" failure="The waiting jobs could not be loaded">
        {(list) =>
          list.jobs.length === 0 ? (
            <EmptyState
              title="No training jobs are waiting"
              detail="Every queued job has its GPU shares."
              action={<ButtonLink to="/admin/requests">Review whole-GPU time requests</ButtonLink>}
            />
          ) : (
            <div className="flex flex-col gap-4">
              <p className="text-base text-text">{poolSummary(list)}</p>
              <ol aria-label="Training jobs waiting for GPU shares" className="flex flex-col divide-y divide-line/70 rounded-lg bg-bg px-6 shadow-cell">
                {list.jobs.map((job) => (
                  <li key={job.id} className="flex flex-wrap items-center justify-between gap-x-6 gap-y-2 py-4">
                    <div className="flex min-w-0 max-w-[68ch] flex-col gap-1">
                      <p className="text-base font-medium text-ink">{`${String(job.position)}. ${job.name}`}</p>
                      <p className="text-sm text-text">{job.reason}</p>
                      <p className="text-xs text-muted">{`${job.researcher}, waiting since ${formatDateTime(job.queued_at)}`}</p>
                    </div>
                    <span className="text-sm font-medium whitespace-nowrap text-ink">{`${String(job.gpu_shares)} × 48 GB`}</span>
                  </li>
                ))}
              </ol>
            </div>
          )
        }
      </QueryStatus>
    </>
  );
}
