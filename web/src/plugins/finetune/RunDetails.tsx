import type { ReactNode } from 'react';
import { Link } from 'react-router';
import { Kpi, KpiRow } from '../../ui/Kpi';
import { Panel } from '../../ui/Panel';
import { Table } from '../../ui/Table';
import type { Artefact, MetricSample, RunDetail } from './api';
import { when } from './RunState';
import { Summary, type SummaryFact } from './Summary';

const GIB = 1024 ** 3;

const artefactLabels: Record<Artefact['kind'], string> = {
  adapter: 'Adapter weights',
  checkpoints: 'Checkpoints',
  weights: 'Full model weights',
};

interface GpuReading {
  at: string;
  memory: number | undefined;
  utilisation: number | undefined;
}

function gpuReadings(samples: readonly MetricSample[]): GpuReading[] {
  const readings = new Map<string, GpuReading>();
  for (const sample of samples) {
    const reading = readings.get(sample.recorded_at) ?? { at: sample.recorded_at, memory: undefined, utilisation: undefined };
    if (sample.metric === 'gpu_memory_used_bytes') {
      reading.memory = sample.value;
    } else if (sample.metric === 'gpu_utilisation_percent') {
      reading.utilisation = sample.value;
    } else {
      continue;
    }
    readings.set(sample.recorded_at, reading);
  }
  return [...readings.values()];
}

function measured(value: number | undefined, format: (value: number) => string) {
  return value === undefined ? 'No data' : format(value);
}

function factsOf(run: RunDetail): SummaryFact[] {
  return [
    { label: run.booking_id === null ? 'Queued' : 'Started', value: when(run.started_at) },
    { label: 'Finished', value: run.finished_at === null ? 'Not yet' : when(run.finished_at) },
    { label: 'Dataset', value: run.dataset },
    { label: 'Engine', value: run.engine === 'aidaptiv' ? 'aiDAPTIV (GPU + SSD)' : 'Standard (GPU only)' },
    ...(run.template === 'full' ? [] : [{ label: 'LoRA rank', value: String(run.lora_rank) }]),
    { label: 'Epochs', value: String(run.epochs) },
  ];
}

export function RunFacts({ run, children }: { run: RunDetail; children?: ReactNode }) {
  return (
    <Summary title="About this run" facts={factsOf(run)}>
      {run.continued_from === null ? null : (
        <p className="text-sm text-text">
          Continued from{' '}
          <Link to={`/finetune/runs/${run.continued_from}`} className="font-medium text-action">
            {run.continued_from_name ?? 'an earlier run'}
          </Link>
        </p>
      )}
      {children}
    </Summary>
  );
}

export function GpuReadings({ samples, live }: { samples: readonly MetricSample[]; live: boolean }) {
  const readings = gpuReadings(samples);
  return (
    <Panel title="GPU readings" flush={readings.length > 0}>
      {readings.length === 0 ? (
        <p className="text-sm text-muted">
          {live
            ? 'Memory and utilisation appear here while the run trains.'
            : 'No GPU readings. None were recorded for this run.'}
        </p>
      ) : (
        <div className="max-h-96 overflow-y-auto">
          <Table
            caption="GPU readings"
            rows={readings}
            rowKey={(reading) => reading.at}
            columns={[
              { header: 'Read at', cell: (reading) => when(reading.at) },
              {
                header: 'Memory used',
                numeric: true,
                cell: (reading) => measured(reading.memory, (bytes) => `${(bytes / GIB).toFixed(1)} GiB`),
              },
              {
                header: 'Utilisation',
                numeric: true,
                cell: (reading) => measured(reading.utilisation, (percent) => `${percent.toFixed(0)}%`),
              },
            ]}
          />
        </div>
      )}
    </Panel>
  );
}

export function TrainingProgress({ samples, live }: { samples: readonly MetricSample[]; live: boolean }) {
  const latest = (metric: MetricSample['metric']) => samples.find((sample) => sample.metric === metric)?.value;
  const loss = latest('training_loss');
  const step = latest('training_step');
  return (
    <Panel title="Training progress">
      {loss === undefined && step === undefined ? (
        <p className="text-sm text-muted">
          {live
            ? 'The step and loss appear here once training starts. The run may wait for a GPU share first.'
            : 'No progress recorded. The run ended before it reported a step.'}
        </p>
      ) : (
        <KpiRow>
          <Kpi label="Step" value={measured(step, (value) => value.toFixed(0))} />
          <Kpi label="Loss" value={measured(loss, (value) => value.toFixed(4))} />
        </KpiRow>
      )}
    </Panel>
  );
}

export function Artefacts({ artefacts, live }: { artefacts: readonly Artefact[]; live: boolean }) {
  return (
    <Panel title="Files from this run" flush={artefacts.length > 0}>
      {artefacts.length === 0 ? (
        <p className="text-sm text-muted">
          {live
            ? 'The adapter weights and checkpoints are listed here when the run finishes.'
            : 'No files recorded. This run ended without files the studio could list.'}
        </p>
      ) : (
        <Table
          caption="Files from this run"
          rows={artefacts}
          rowKey={(artefact) => artefact.kind}
          columns={[
            { header: 'File', cell: (artefact) => artefactLabels[artefact.kind] },
            { header: 'Folder on the GPU cluster', cell: (artefact) => <span className="font-mono text-xs break-all">{artefact.location}</span> },
          ]}
        />
      )}
    </Panel>
  );
}

export function JobSpecification({ run }: { run: RunDetail }) {
  return (
    <details>
      <summary className="cursor-pointer text-sm font-medium text-ink">Job specification</summary>
      <p className="mt-3 text-sm text-muted">
        The Kubernetes Job created in namespace <span className="font-mono">{run.namespace}</span>.{' '}
        {run.engine === 'aidaptiv'
          ? 'aiDAPTIV needs its SSD drive, so the job runs privileged; the studio entry script locks it to its own GPU share before training starts.'
          : 'It runs without privileges, host access or a service account token.'}
      </p>
      <pre className="mt-3 overflow-x-auto rounded-lg bg-side p-4 font-mono text-xs">
        {JSON.stringify(run.job_spec, null, 2)}
      </pre>
    </details>
  );
}
