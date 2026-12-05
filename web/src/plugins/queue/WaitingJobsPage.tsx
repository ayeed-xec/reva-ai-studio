import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { Table } from '../../ui/Table';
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
        subtitle="Researchers' training jobs start in the order they were queued, as soon as enough GPU shares are free. GPU shares booked for sessions or used by research models are never given to a waiting job."
      />
      <QueryStatus query={waiting} loading="Loading the waiting jobs" failure="The waiting jobs could not be loaded">
        {(list) =>
          list.jobs.length === 0 ? (
            <EmptyState
              title="No training jobs are waiting"
              detail="Every queued job has its GPU shares. New jobs appear here while they wait; meanwhile you can review whole-GPU time requests."
              action={<ButtonLink to="/admin/requests">Review whole-GPU time requests</ButtonLink>}
            />
          ) : (
            <>
              <p className="mb-3 text-sm text-muted">{poolSummary(list)}</p>
              <Table
                caption="Training jobs waiting for GPU shares"
                rows={list.jobs}
                rowKey={(job) => job.id}
                columns={[
                  { header: 'Place in line', cell: (job) => String(job.position) },
                  { header: 'Job', cell: (job) => <span className="font-medium text-ink">{job.name}</span> },
                  { header: 'Researcher', cell: (job) => job.researcher },
                  { header: 'GPU shares', cell: (job) => `${String(job.gpu_shares)} × 48 GB` },
                  { header: 'Why it waits', cell: (job) => job.reason },
                ]}
              />
            </>
          )
        }
      </QueryStatus>
    </>
  );
}
