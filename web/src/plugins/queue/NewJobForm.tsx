import { useState, type FormEvent } from 'react';
import { Link } from 'react-router';
import { Button } from '../../ui/Button';
import { Field, Select, TextInput } from '../../ui/Field';
import type { Board, NewJob } from './api';

const DEFAULT_HOURS = 8;
const MAX_FOLDER = 63;

interface NewJobFormProps {
  board: Board;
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
  const open = board.windows.filter(
    (window) =>
      window.state === 'approved' && Date.parse(window.starts_at) <= now && now < Date.parse(window.ends_at),
  );
  return Math.min(board.pool_shares, Math.max(1, ...open.map((window) => window.gpu_shares)));
}

export function NewJobForm({ board, submitting, failure, onSubmit }: NewJobFormProps) {
  const [name, setName] = useState('');
  const [command, setCommand] = useState('');
  const [shares, setShares] = useState('1');
  const [image, setImage] = useState(board.images.at(0) ?? '');
  const [hours, setHours] = useState(String(Math.min(DEFAULT_HOURS, board.max_run_hours)));
  const [folder, setFolder] = useState<string | null>(null);
  const [datasets, setDatasets] = useState('');
  const checkpointFolder = folder ?? folderFor(name);

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    onSubmit({
      name: name.trim(),
      image,
      command: command.trim().split(/\s+/),
      gpu_shares: Number(shares),
      max_run_hours: Number(hours),
      checkpoint_folder: checkpointFolder,
      datasets: datasets
        .split(/[\s,]+/)
        .map((slug) => slug.trim())
        .filter((slug) => slug !== ''),
    });
  }

  return (
    <form aria-label="Queue a training job" onSubmit={submit} className="flex max-w-xl flex-col gap-4">
      <Field label="Job name" hint="A short name you will recognise, such as resnet-baseline.">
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
      <Field label="Command" hint="What starts your training, such as python train.py --epochs 10.">
        {(control) => (
          <TextInput
            {...control}
            required
            value={command}
            onChange={(event) => {
              setCommand(event.target.value);
            }}
          />
        )}
      </Field>
      <Field
        label="GPU shares"
        hint="One share is 48 GB of GPU memory. More than one needs approved whole-GPU time at night or at the weekend."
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
      <p className="rounded-box border border-line bg-side px-3 py-2 text-sm text-text">
        Your script finds its checkpoint folder in the <span className="font-mono">CHECKPOINT_DIR</span> environment
        variable. Save checkpoints there and load the newest one when the script starts, so the job continues after a
        stop or a pause.
      </p>
      <Field
        label="Datasets (optional)"
        hint="Short names from the Datasets page, separated by commas, such as kannada-reviews. Each one is read-only at /datasets/<name>/ while the job runs."
      >
        {(control) => (
          <TextInput
            {...control}
            value={datasets}
            onChange={(event) => {
              setDatasets(event.target.value);
            }}
          />
        )}
      </Field>
      <details className="flex flex-col gap-3">
        <summary className="cursor-pointer text-sm font-medium text-ink">More options (the defaults are fine)</summary>
        <div className="mt-3 flex flex-col gap-4">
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
          <Field
            label="Time limit in hours"
            hint={`The job is asked to stop, with two minutes to save a checkpoint, after this long. At most ${String(board.max_run_hours)} hours.`}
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
      <div>
        <Button type="submit" variant="primary" disabled={submitting}>
          {submitting ? 'Queuing the job' : 'Queue the job'}
        </Button>
      </div>
    </form>
  );
}
