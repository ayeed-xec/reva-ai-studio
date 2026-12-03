import { Kpi, KpiRow } from '../../ui/Kpi';
import { Panel } from '../../ui/Panel';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import type { Artefact, MetricSample, RunDetail } from './api';
import { stateLabels, when } from './RunState';

const GIB = 1024 ** 3;

const artefactLabels: Record<Artefact['kind'], string> = {
  adapter: 'Adapter weights',
  checkpoints: 'Checkpoints',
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
    } else {
      reading.utilisation = sample.value;
    }
    readings.set(sample.recorded_at, reading);
  }
  return [...readings.values()];
}

function measured(value: number | undefined, format: (value: number) => string) {
  return value === undefined ? 'No data' : format(value);
}

export function RunFacts({ run }: { run: RunDetail }) {
  return (
    <div className="flex flex-col gap-2">
      <KpiRow>
        <Kpi label="State" value={stateLabels[run.state]} />
        <Kpi label={run.booking_id === null ? 'Queued' : 'Started'} value={when(run.started_at)} />
        <Kpi label="Finished" value={run.finished_at === null ? 'Not yet' : when(run.finished_at)} />
        <Kpi label="LoRA rank" value={String(run.lora_rank)} />
        <Kpi label="Epochs" value={String(run.epochs)} />
      </KpiRow>
      {run.outcome === null ? null : <p className="text-sm text-text">{run.outcome}</p>}
    </div>
  );
}

export function GpuReadings({ samples }: { samples: readonly MetricSample[] }) {
  const readings = gpuReadings(samples);
  return (
    <Panel title="GPU readings">
      {readings.length === 0 ? (
        <EmptyState
          title="No GPU readings yet"
          detail="Memory and utilisation of the booked slice are recorded, at most once a minute, whenever the run is checked while it trains."
        />
      ) : (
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
      )}
    </Panel>
  );
}

export function Artefacts({ artefacts }: { artefacts: readonly Artefact[] }) {
  return (
    <Panel title="Artefacts">
      {artefacts.length === 0 ? (
        <EmptyState
          title="No artefacts yet"
          detail="The adapter weights and checkpoints are listed here when the run finishes."
        />
      ) : (
        <Table
          caption="Artefacts"
          rows={artefacts}
          rowKey={(artefact) => artefact.kind}
          columns={[
            { header: 'Artefact', cell: (artefact) => artefactLabels[artefact.kind] },
            { header: 'Location', cell: (artefact) => <span className="font-mono">{artefact.location}</span> },
          ]}
        />
      )}
    </Panel>
  );
}

export function JobSpecification({ run }: { run: RunDetail }) {
  return (
    <Panel title="Job specification">
      <p className="mb-2 text-sm text-muted">
        The Kubernetes Job created in namespace <span className="font-mono">{run.namespace}</span>. It runs without
        privileges, host access or a service account token.
      </p>
      <pre className="overflow-x-auto rounded-box border border-line bg-side p-3 font-mono text-xs">
        {JSON.stringify(run.job_spec, null, 2)}
      </pre>
    </Panel>
  );
}
