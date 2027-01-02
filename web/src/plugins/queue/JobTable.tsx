import { useState } from 'react';
import { Button } from '../../ui/Button';
import { ConfirmButton } from '../../ui/Dialog';
import { Table } from '../../ui/Table';
import type { Job } from './api';
import { JobDetails } from './JobDetails';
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
    return (
      <div className="flex min-w-0 flex-col gap-0.5">
        <span className="font-medium text-ink">Training</span>
        <span className="text-xs break-all text-muted">Checkpoints go to {job.checkpoint_dir}</span>
      </div>
    );
  }
  return <span className="text-muted">{job.outcome ?? 'No result recorded'}</span>;
}

function Action({ job, busy, onStop, onResume, onDelete }: { job: Job } & Omit<JobTableProps, 'jobs'>) {
  if (job.state === 'waiting' || job.state === 'running') {
    return (
      <ConfirmButton
        size="sm"
        disabled={busy}
        aria-label={`Stop ${job.name}`}
        title={`Stop ${job.name}?`}
        detail={
          job.state === 'running'
            ? 'Training ends now. Checkpoints saved so far are kept, and Resume continues from the last one.'
            : 'It loses its place in the queue. Resume puts it back at the end.'
        }
        confirm="Stop the job"
        danger
        onConfirm={() => {
          onStop(job);
        }}
      >
        Stop
      </ConfirmButton>
    );
  }
  const remove = (
    <ConfirmButton
      variant="ghost"
      size="sm"
      disabled={busy}
      aria-label={`Delete ${job.name} from the list`}
      title={`Delete ${job.name} from the list?`}
      detail="The job leaves your list and cannot be resumed. Its checkpoints stay in its folder."
      confirm="Delete the job"
      danger
      onConfirm={() => {
        onDelete(job);
      }}
    >
      Delete
    </ConfirmButton>
  );
  if (job.state === 'failed' || job.state === 'stopped') {
    return (
      <>
        <Button
          size="sm"
          disabled={busy}
          aria-label={`Resume ${job.name} from its last checkpoint`}
          onClick={() => {
            onResume(job);
          }}
        >
          Resume
        </Button>
        {remove}
      </>
    );
  }
  return remove;
}

export function JobTable({ jobs, busy, onStop, onResume, onDelete }: JobTableProps) {
  const [opened, setOpened] = useState<string | null>(null);
  const shown = jobs.find((job) => job.id === opened);
  return (
    <>
    <Table
      caption="Your training jobs"
      rows={jobs}
      rowKey={(job) => job.id}
      columns={[
        { header: 'Job', cell: (job) => (
          <div className="flex flex-col items-start gap-0.5">
            <span className="font-medium text-ink">{job.name}</span>
            <button
              type="button"
              aria-label={`Details of ${job.name}`}
              className="text-xs font-medium text-action hover:text-action-hover"
              onClick={() => {
                setOpened(job.id);
              }}
            >
              Details
            </button>
          </div>
        ) },
        { header: 'State', cell: (job) => <JobStatePill state={job.state} /> },
        { header: 'Progress', cell: (job) => <Progress job={job} /> },
        { header: 'GPU', cell: (job) => <span className="whitespace-nowrap">{`${String(job.gpu_shares)} × 48 GB`}</span> },
        {
          header: 'Action',
          cell: (job) => (
            <div className="flex justify-end gap-2 sm:grid sm:w-44 sm:grid-cols-2">
              <Action job={job} busy={busy} onStop={onStop} onResume={onResume} onDelete={onDelete} />
            </div>
          ),
        },
      ]}
    />
    {shown === undefined ? null : (
      <JobDetails
        job={shown}
        onClose={() => {
          setOpened(null);
        }}
      />
    )}
    </>
  );
}
