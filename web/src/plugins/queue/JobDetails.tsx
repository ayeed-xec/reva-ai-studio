import { Button, ButtonLink } from '../../ui/Button';
import { Dialog, DialogActions } from '../../ui/Dialog';
import { formatDateTime } from '../../ui/formatDate';
import { isLive, type Job } from './api';
import { joinCommand } from './command';

function facts(job: Job) {
  const time = (label: string, at: string | null) => (at === null ? [] : [{ label, value: formatDateTime(at) }]);
  return [
    ...(job.outcome === null ? [] : [{ label: 'Result', value: job.outcome }]),
    ...(job.waiting_reason === null ? [] : [{ label: 'Why it waits', value: job.waiting_reason }]),
    ...time('Queued', job.queued_at),
    ...time('Started', job.started_at),
    ...time('Ended', job.finished_at),
    { label: 'Attempt', value: String(job.attempt) },
    { label: 'GPU', value: `${String(job.gpu_shares)} × 48 GB` },
    { label: 'Time limit', value: `${String(job.max_run_hours)} h` },
  ];
}

function paths(job: Job) {
  return [
    { label: 'Command', value: joinCommand(job.command) },
    { label: 'Container image', value: job.image },
    { label: 'Checkpoint folder', value: job.checkpoint_dir },
    ...(job.datasets.length === 0
      ? []
      : [{ label: 'Datasets', value: job.datasets.map((slug) => `/datasets/${slug}/`).join('\n') }]),
  ];
}

export function JobDetails({ job, onClose }: { job: Job; onClose: () => void }) {
  return (
    <Dialog title={job.name} onClose={onClose} wide>
      <dl className="grid gap-x-6 gap-y-3 text-sm sm:grid-cols-[9rem_minmax(0,1fr)]">
        {facts(job).map(({ label, value }) => (
          <div key={label} className="contents">
            <dt className="text-muted">{label}</dt>
            <dd className="-mt-2 text-ink sm:mt-0">{value}</dd>
          </div>
        ))}
        {paths(job).map(({ label, value }) => (
          <div key={label} className="contents">
            <dt className="text-muted">{label}</dt>
            <dd className="-mt-2 font-mono text-xs leading-5 break-all whitespace-pre-wrap text-ink sm:mt-0">{value}</dd>
          </div>
        ))}
      </dl>
      <DialogActions>
        <Button onClick={onClose}>Close</Button>
        {isLive(job.state) ? null : (
          <ButtonLink to={`/experiments/new?from=${job.id}`} variant="primary">
            Change and queue again
          </ButtonLink>
        )}
      </DialogActions>
    </Dialog>
  );
}
