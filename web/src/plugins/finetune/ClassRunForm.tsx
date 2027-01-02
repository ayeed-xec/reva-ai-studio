import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useState, type ChangeEvent, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { Field, Select, TextInput } from '../../ui/Field';
import { SplitLayout } from '../../ui/SplitLayout';
import { optionsKey, gigabytes, uploadDataset, type ClassOptions, type ClassRun } from './api';
import { Summary } from './Summary';

interface ClassRunFormProps {
  options: ClassOptions;
  starting: boolean;
  failure: string | undefined;
  onStart: (run: ClassRun) => void;
}

const fileInput =
  'w-full rounded-box bg-side p-2 text-sm text-muted file:mr-4 file:h-9 file:cursor-pointer file:rounded-pill file:border file:border-line-strong file:bg-bg file:px-4 file:text-sm file:font-medium file:text-ink';
const KIB = 1024;
const RANKS: readonly ClassRun['lora_rank'][] = [8, 16];
const SEQ_LENS: readonly ClassRun['seq_len'][] = [256, 512, 1024];

function pick<T extends number>(choices: readonly T[], value: string, fallback: T): T {
  return choices.find((choice) => String(choice) === value) ?? fallback;
}

function numbers(values: readonly number[], unit: string) {
  return values.map((value) => ({ value: String(value), label: `${String(value)}${unit}` }));
}

function range(last: number) {
  return Array.from({ length: last }, (_, index) => index + 1);
}

function DatasetUpload({ maxKib, onUploaded }: { maxKib: number; onUploaded: (id: string) => void }) {
  const queryClient = useQueryClient();
  const upload = useMutation({
    mutationFn: (file: { name: string; content: string }) => uploadDataset(file.name, file.content),
    onSuccess: async (id) => {
      await queryClient.invalidateQueries({ queryKey: optionsKey });
      onUploaded(id);
    },
  });
  const [tooLarge, setTooLarge] = useState<string>();

  async function chosen(event: ChangeEvent<HTMLInputElement>) {
    const file = event.target.files?.[0];
    if (file === undefined) {
      return;
    }
    if (file.size > maxKib * KIB) {
      setTooLarge(`${file.name} is ${String(Math.ceil(file.size / KIB))} KB; class datasets may be up to ${String(maxKib)} KB.`);
      return;
    }
    setTooLarge(undefined);
    upload.mutate({ name: file.name.replace(/\.jsonl$/, ''), content: await file.text() });
  }

  const problem = tooLarge ?? upload.error?.message;
  return (
    <Field
      label="Upload a dataset"
      hint={`A .jsonl file of up to ${String(maxKib)} KB with one example per line, such as {"text": "Question: ... Answer: ..."}.`}
      error={problem}
    >
      {(control) => (
        <input
          {...control}
          type="file"
          accept=".jsonl,application/jsonl,text/plain"
          disabled={upload.isPending}
          className={fileInput}
          onChange={(event) => {
            void chosen(event);
          }}
        />
      )}
    </Field>
  );
}

export function ClassRunForm({ options, starting, failure, onStart }: ClassRunFormProps) {
  const [name, setName] = useState('');
  const [model, setModel] = useState(options.models.at(0)?.id ?? '');
  const [dataset, setDataset] = useState(options.datasets.at(0)?.id ?? options.library.at(0)?.id ?? '');
  const [rank, setRank] = useState(String(options.defaults.lora_rank));
  const [microBatch, setMicroBatch] = useState(String(options.defaults.micro_batch));
  const [seqLen, setSeqLen] = useState(String(options.defaults.seq_len));
  const [epochs, setEpochs] = useState(String(options.defaults.epochs));
  const needs = options.models.find((option) => option.id === model)?.needs_mib;
  const noMinutes = options.minutes_left === 0;

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    onStart({
      name: name.trim(),
      base_model: model,
      dataset_id: dataset,
      lora_rank: pick(RANKS, rank, 16),
      micro_batch: Number(microBatch),
      seq_len: pick(SEQ_LENS, seqLen, 512),
      epochs: Number(epochs),
    });
  }

  const facts = [
    { label: 'Run', value: name.trim() === '' ? 'Not named yet' : name.trim() },
    { label: 'Model', value: options.models.find((option) => option.id === model)?.label ?? 'Not chosen' },
    { label: 'Passes', value: epochs },
    { label: 'Waiting now', value: String(options.queue.waiting) },
  ];

  return (
    <form aria-label="New class fine-tune run" onSubmit={submit}>
      <SplitLayout
        aside={
          <Summary title="Your run" facts={facts}>
            <p className="text-sm text-muted">
              {noMinutes
                ? 'You have used all of today’s fine-tune minutes. They come back at midnight.'
                : `Your run joins the class queue and trains for up to ${String(Math.min(options.run_minutes, options.minutes_left))} minutes. You have ${String(options.minutes_left)} minutes left today.`}
            </p>
            {failure === undefined ? null : (
              <p role="alert" className="text-sm font-medium text-err">
                {failure}
              </p>
            )}
            <div className="grid">
              <Button type="submit" variant="primary" disabled={starting || noMinutes || dataset === ''}>
                {starting ? 'Joining the queue' : 'Start run'}
              </Button>
            </div>
          </Summary>
        }
      >
        <div className="flex flex-col gap-6">
          <div className="grid items-start gap-x-5 gap-y-6 sm:grid-cols-2">
            <Field label="Run name" hint="Such as quiz-answers-1.">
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
            <Field
              label="Base model"
              hint={
                needs === undefined
                  ? 'Choose a model.'
                  : `Needs about ${gigabytes(needs)} of the ${gigabytes(options.budget_mib)} a class run may use, with the usual settings.`
              }
            >
              {(control) => (
                <Select
                  {...control}
                  value={model}
                  options={options.models.map((option) => ({ value: option.id, label: option.label }))}
                  onChange={(event) => {
                    setModel(event.target.value);
                  }}
                />
              )}
            </Field>
          </div>
          <Field
            label="Dataset"
            hint={
              options.datasets.length === 0 && options.library.length === 0
                ? 'Upload a dataset below first, or add a small JSON Lines file on the Datasets page.'
                : 'One you uploaded here, or one of your own datasets from the Datasets page that is small enough.'
            }
          >
            {(control) => (
              <Select
                {...control}
                value={dataset}
                options={[
                  ...options.datasets.map((option) => ({
                    value: option.id,
                    label: `${option.name}, ${String(option.examples)} examples`,
                  })),
                  ...options.library.map((option) => ({
                    value: option.id,
                    label: `${option.name}, v${String(option.version)} from your datasets`,
                  })),
                ]}
                onChange={(event) => {
                  setDataset(event.target.value);
                }}
              />
            )}
          </Field>
          <DatasetUpload maxKib={options.dataset_max_kib} onUploaded={setDataset} />
          <details>
            <summary className="cursor-pointer text-sm font-medium">Advanced settings</summary>
            <p className="mt-2 text-sm text-muted">
              The usual settings suit most datasets. Longer sequences and bigger batches need more memory; a run that
              needs more than {gigabytes(options.budget_mib)} is refused.
            </p>
            <div className="mt-5 grid items-start gap-x-5 gap-y-6 sm:grid-cols-2">
              <Field label="LoRA rank">
                {(control) => (
                  <Select
                    {...control}
                    value={rank}
                    options={numbers(RANKS, '')}
                    onChange={(event) => {
                      setRank(event.target.value);
                    }}
                  />
                )}
              </Field>
              <Field label="Examples per step">
                {(control) => (
                  <Select
                    {...control}
                    value={microBatch}
                    options={numbers(range(options.max_micro_batch), '')}
                    onChange={(event) => {
                      setMicroBatch(event.target.value);
                    }}
                  />
                )}
              </Field>
              <Field label="Sequence length">
                {(control) => (
                  <Select
                    {...control}
                    value={seqLen}
                    options={numbers(SEQ_LENS, ' tokens')}
                    onChange={(event) => {
                      setSeqLen(event.target.value);
                    }}
                  />
                )}
              </Field>
              <Field label="Passes over the dataset">
                {(control) => (
                  <Select
                    {...control}
                    value={epochs}
                    options={numbers(range(options.max_epochs), '')}
                    onChange={(event) => {
                      setEpochs(event.target.value);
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
