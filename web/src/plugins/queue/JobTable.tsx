import { Button } from '../../ui/Button';
import { Table } from '../../ui/Table';
import type { Job } from './api';
import { JobStatePill } from './labels';

interface JobTableProps {
  jobs: readonly Job[];
  busy: boolean;
  onStop: (job: Job) => void;
  onResume: (job: Job) => void;
  onDelete: (job: Job) => void;
}

function Progress({ job }: { job: Job }) {
  if (job.state === 'waiting' && job.position !== null) {
    return (
      <div className="flex flex-col gap-0.5">
        <span className="font-medium text-ink">Number {job.position} in the queue</span>
        {job.waiting_reason === null ? null : <span className="text-xs text-muted">{job.waiting_reason}</span>}
      </div>
    );
  }
  if (job.state === 'running') {
    return <span>Training. Checkpoints go to {job.checkpoint_dir}</span>;
  }
  return <span className="text-muted">{job.outcome ?? '—'}</span>;
}

function Action({ job, busy, onStop, onResume, onDelete }: { job: Job } & Omit<JobTableProps, 'jobs'>) {
  if (job.state === 'waiting' || job.state === 'running') {
    return (
      <Button
        disabled={busy}
        aria-label={`Stop ${job.name}`}
        onClick={() => {
          onStop(job);
        }}
      >
        Stop
      </Button>
    );
  }
  const remove = (
    <Button
      disabled={busy}
      aria-label={`Delete ${job.name} from the list`}
      onClick={() => {
        onDelete(job);
      }}
    >
      Delete
    </Button>
  );
  if (job.state === 'failed' || job.state === 'stopped') {
    return (
      <div className="flex gap-2">
        <Button
          disabled={busy}
          aria-label={`Resume ${job.name} from its last checkpoint`}
          onClick={() => {
            onResume(job);
          }}
        >
          Resume
        </Button>
        {remove}
      </div>
    );
  }
  return remove;
}

export function JobTable({ jobs, busy, onStop, onResume, onDelete }: JobTableProps) {
  return (
    <Table
      caption="Your training jobs"
      rows={jobs}
      rowKey={(job) => job.id}
      columns={[
        { header: 'Job name', cell: (job) => <span className="font-medium text-ink">{job.name}</span> },
        { header: 'State', cell: (job) => <JobStatePill state={job.state} /> },
        { header: 'Where it is', cell: (job) => <Progress job={job} /> },
        { header: 'GPU shares', cell: (job) => `${String(job.gpu_shares)} × 48 GB` },
        {
          header: 'Action',
          cell: (job) => <Action job={job} busy={busy} onStop={onStop} onResume={onResume} onDelete={onDelete} />,
        },
      ]}
    />
  );
}
