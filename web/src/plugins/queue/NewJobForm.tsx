import { useQuery } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { Link } from 'react-router';
import { Button } from '../../ui/Button';
import { Field, Select, TextInput } from '../../ui/Field';
import { SplitLayout } from '../../ui/SplitLayout';
import { gpuTimeQuery, isOpenNow, type Board, type Job, type NewJob } from './api';
import { joinCommand, splitCommand } from './command';
import { DatasetChoice, slugsIn } from './DatasetChoice';
import { Summary } from './Summary';

const DEFAULT_HOURS = 8;
const MAX_FOLDER = 63;

interface NewJobFormProps {
  board: Board;
  from?: Job | undefined;
  submitting: boolean;
  failure: string | undefined;
  onSubmit: (job: NewJob) => void;
}

export function folderFor(name: string) {
  return name
    .toLowerCase()
    .replace(/[^a-z0-9_-]+/g, '-')
    .replace(/^[^a-z0-9]+/, '')
    .slice(0, MAX_FOLDER);
}

function range(count: number) {
  return Array.from({ length: count }, (_, index) => String(index + 1));
}

function sharesAllowedNow(board: Board, now = Date.now()) {
  const open = board.windows.filter((window) => isOpenNow(window, now));
  return Math.min(board.pool_shares, Math.max(1, ...open.map((window) => window.gpu_shares)));
}

function folderOf(job: Job, base: string) {
  return (job.checkpoint_dir.startsWith(base) ? job.checkpoint_dir.slice(base.length) : '').replaceAll('/', '');
}

function hoursText(minutes: number) {
  const rest = minutes % 60;
  return rest === 0 ? `${String(minutes / 60)} h` : `${String(Math.floor(minutes / 60))} h ${String(rest)} min`;
}

export function NewJobForm({ board, from, submitting, failure, onSubmit }: NewJobFormProps) {
  const [name, setName] = useState(from?.name ?? '');
  const [command, setCommand] = useState(from === undefined ? '' : joinCommand(from.command));
  const [problem, setProblem] = useState<string>();
  const [shares, setShares] = useState(String(Math.min(from?.gpu_shares ?? 1, sharesAllowedNow(board))));
  const [image, setImage] = useState(
    from !== undefined && board.images.includes(from.image) ? from.image : (board.images.at(0) ?? ''),
  );
  const [hours, setHours] = useState(String(Math.min(from?.max_run_hours ?? DEFAULT_HOURS, board.max_run_hours)));
  const [folder, setFolder] = useState<string | null>(
    from === undefined ? null : folderOf(from, board.checkpoint_base) || null,
  );
  const [datasets, setDatasets] = useState(from?.datasets.join(', ') ?? '');
  const left = useQuery(gpuTimeQuery).data;
  const needed = Number(shares) * Number(hours) * 60;
  const short = left !== undefined && needed > left;
  const checkpointFolder = folder ?? folderFor(name);

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    const split = splitCommand(command.trim());
    if (split.words === null) {
      setProblem(split.problem);
      return;
    }
    onSubmit({
      name: name.trim(),
      image,
      command: split.words,
      gpu_shares: Number(shares),
      max_run_hours: Number(hours),
      checkpoint_folder: checkpointFolder,
      datasets: slugsIn(datasets),
    });
  }

  const facts = [
    { label: 'Job', value: name.trim() === '' ? 'Not named yet' : name.trim() },
    { label: 'GPU', value: `${shares} × 48 GB` },
    { label: 'GPU time needed', value: hoursText(needed) },
    ...(left === undefined ? [] : [{ label: 'GPU time you have', value: hoursText(left) }]),
    { label: 'Free shares now', value: board.free_shares === null ? 'Not known' : String(board.free_shares) },
  ];

  return (
    <form aria-label="Queue a training job" onSubmit={submit}>
      <SplitLayout
        aside={
          <Summary title="Your job" facts={facts}>
            <p className="text-sm text-muted">It waits in the queue and starts on its own when a GPU share is free.</p>
            {short ? (
              <p role="status" className="text-sm font-medium text-warn">
                You do not have enough GPU time for this. Lower the time limit, or ask the AI Lab administrators for
                more.
              </p>
            ) : null}
            {failure === undefined ? null : (
              <div role="alert" className="flex flex-col gap-1 text-sm font-medium text-err">
                <p>{failure}</p>
                {Number(shares) > 1 ? (
                  <Link to="/experiments/whole-gpu" className="text-action">
                    Ask for whole-GPU time
                  </Link>
                ) : null}
              </div>
            )}
            <div className="grid">
              <Button type="submit" variant="primary" disabled={submitting}>
                {submitting ? 'Queuing the job' : 'Queue the job'}
              </Button>
            </div>
          </Summary>
        }
      >
        <div className="flex flex-col gap-6">
          <Field label="Job name" hint="Such as resnet-baseline.">
            {(control) => (
              <TextInput
                {...control}
                required
                maxLength={80}
                value={name}
                onChange={(event) => {
                  setName(event.target.value);
                }}
              />
            )}
          </Field>
          <div className="grid items-start gap-x-5 gap-y-6 sm:grid-cols-2">
            <Field
              label="GPU shares"
              hint="More than one needs approved whole-GPU time."
            >
              {(control) => (
                <Select
                  {...control}
                  value={shares}
                  options={range(sharesAllowedNow(board)).map((count) => ({ value: count, label: `${count} × 48 GB` }))}
                  onChange={(event) => {
                    setShares(event.target.value);
                  }}
                />
              )}
            </Field>
            <Field
              label="Time limit in hours"
              hint={`At most ${String(board.max_run_hours)}. Then it gets two minutes to save a checkpoint and stops.`}
            >
              {(control) => (
                <TextInput
                  {...control}
                  type="number"
                  min={1}
                  max={board.max_run_hours}
                  required
                  value={hours}
                  onChange={(event) => {
                    setHours(event.target.value);
                  }}
                />
              )}
            </Field>
          </div>
          <Field label="Command" hint="Such as python train.py --epochs 10. Put quotes around words that belong together." error={problem}>
            {(control) => (
              <TextInput
                {...control}
                required
                value={command}
                onChange={(event) => {
                  setCommand(event.target.value);
                  setProblem(undefined);
                }}
              />
            )}
          </Field>
          <p className="text-sm text-muted">
            Save checkpoints in the folder named by <code className="font-mono text-text">CHECKPOINT_DIR</code> and load
            the newest one when your script starts. The job then continues after a stop or a pause.
          </p>
          <DatasetChoice value={datasets} onChange={setDatasets} />
          <details
            onInvalidCapture={(event) => {
              const firstInvalid = event.currentTarget.closest('form')?.querySelector('input:invalid') ?? null;
              if (event.currentTarget.contains(firstInvalid)) event.currentTarget.open = true;
            }}
          >
            <summary className="cursor-pointer text-sm font-medium text-ink">More options</summary>
            <div className="mt-5 flex flex-col gap-6">
              <div>
                <Field label="Container image" hint="The software your command runs in.">
                  {(control) => (
                    <Select
                      {...control}
                      value={image}
                      options={board.images.map((option) => ({ value: option, label: option }))}
                      onChange={(event) => {
                        setImage(event.target.value);
                      }}
                    />
                  )}
                </Field>
              </div>
              <Field
                label="Checkpoint folder"
                hint={`Saved under ${board.checkpoint_base}${checkpointFolder === '' ? '' : `${checkpointFolder}/`}. Use the same folder again to continue an earlier job.`}
              >
                {(control) => (
                  <TextInput
                    {...control}
                    required
                    maxLength={MAX_FOLDER}
                    pattern="[a-z0-9][a-z0-9_\-]*"
                    value={checkpointFolder}
                    onChange={(event) => {
                      setFolder(event.target.value);
                    }}
                  />
                )}
              </Field>
            </div>
          </details>
        </div>
      </SplitLayout>
    </form>
  );
}
