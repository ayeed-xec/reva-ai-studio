import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useEffect, useState } from 'react';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button, ButtonLink } from '../../ui/Button';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { useToasts } from '../../ui/toasts';
import { formatMoment } from './labels';
import {
  startTrial,
  trialQuery,
  trialStateLabels,
  type LabTrial,
  type LabTrialEntry,
  type TrialSource,
} from './trialApi';

function Checks({ trial }: { trial: LabTrial }) {
  if (trial.checks.length === 0) {
    return null;
  }
  return (
    <Table
      caption="Hidden checks"
      rows={trial.checks}
      rowKey={(check) => check.name}
      columns={[
        { header: 'Check', cell: (check) => <code className="font-mono">{check.name}</code> },
        {
          header: 'Result',
          cell: (check) => (check.passed ? <Pill tone="ok">Passed</Pill> : <Pill tone="err">Failed</Pill>),
        },
        { header: 'Marks', numeric: true, cell: (check) => (check.passed ? check.points : 0) },
        { header: 'Why it failed', cell: (check) => <span className="whitespace-pre-wrap">{check.message}</span> },
      ]}
    />
  );
}

function Output({ trial }: { trial: LabTrial }) {
  const shown = trial.output.filter((cell) => cell.text !== '' || cell.error !== '');
  if (shown.length === 0) {
    return null;
  }
  return (
    <details className="text-sm">
      <summary className="cursor-pointer font-semibold text-ink">{`Output of the solution (${String(shown.length)} cells)`}</summary>
      <ol className="mt-2 flex flex-col gap-3">
        {shown.map((cell, index) => (
          <li key={String(index)} className="flex flex-col gap-1">
            <pre className="overflow-x-auto rounded-box bg-side p-2 font-mono text-xs">{cell.source}</pre>
            {cell.text === '' ? null : <pre className="overflow-x-auto p-2 font-mono text-xs">{cell.text}</pre>}
            {cell.error === '' ? null : (
              <pre className="overflow-x-auto rounded-box bg-err-bg p-2 font-mono text-xs text-err">{cell.error}</pre>
            )}
          </li>
        ))}
      </ol>
    </details>
  );
}

function Experiments({ trial }: { trial: LabTrial }) {
  if (trial.experiments.length === 0) {
    return null;
  }
  return (
    <Table
      caption="Experiments in this trial"
      rows={trial.experiments}
      rowKey={(experiment) => experiment.experiment_id}
      columns={[
        { header: 'Experiment', cell: (experiment) => experiment.title },
        {
          header: 'Result',
          cell: (experiment) =>
            experiment.outcome === 'checked' ? <Pill tone="ok">Checked</Pill> : <Pill tone="warn">{trialStateLabels[experiment.outcome]}</Pill>,
        },
        { header: 'Seconds', numeric: true, cell: (experiment) => (experiment.seconds === null ? 'Not timed' : String(experiment.seconds)) },
        {
          header: 'Peak GPU memory',
          cell: (experiment) =>
            experiment.peak_memory_mb === null ? 'Not reported by the grader' : `${String(experiment.peak_memory_mb)} MB`,
        },
        { header: 'Why', cell: (experiment) => experiment.reason ?? '' },
      ]}
    />
  );
}

function Result({ trial }: { trial: LabTrial }) {
  const tone = trial.state === 'checked' && trial.points_earned === trial.points_possible ? 'ok' : 'warn';
  return (
    <div className="flex flex-col gap-3">
      <div className="flex flex-wrap items-center gap-2 text-sm">
        <Pill tone={trial.state === 'running' ? 'info' : tone}>{trialStateLabels[trial.state]}</Pill>
        <span className="text-muted">{`Trial of version ${String(trial.version)}, started ${formatMoment(trial.started_at)}`}</span>
        <ButtonLink to={trial.notebook_path}>Open the student notebook</ButtonLink>
      </div>
      {trial.state === 'running' ? (
        <p className="text-sm text-muted">Running the solution against the hidden checks. This takes up to two minutes.</p>
      ) : null}
      {trial.state === 'checked' ? (
        <p className="text-sm text-text">{`The solution scored ${String(trial.points_earned)} of ${String(trial.points_possible)} marks.`}</p>
      ) : null}
      {trial.reason === null ? null : <p className="text-sm text-err">{trial.reason}</p>}
      <Experiments trial={trial} />
      <Checks trial={trial} />
      <Output trial={trial} />
    </div>
  );
}

function Running({ source, trial }: { source: TrialSource; trial: string }) {
  const query = useQuery(trialQuery(source, trial));
  const queryClient = useQueryClient();
  const finished = query.data !== undefined && query.data.state !== 'running';
  const measuredLab = source.kind === 'lab' ? source.lab : null;
  useEffect(() => {
    if (finished && measuredLab !== null) {
      void queryClient.invalidateQueries({ queryKey: ['labs', 'lab', measuredLab] });
    }
  }, [finished, queryClient, measuredLab]);
  return (
    <QueryStatus query={query} loading="Loading the trial" failure="The trial could not be loaded">
      {(loaded) => <Result trial={loaded} />}
    </QueryStatus>
  );
}

export function TrialPanel({ source, primary = false }: { source: TrialSource; primary?: boolean }) {
  const [trial, setTrial] = useState<string | null>(null);
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const start = useMutation({
    mutationFn: () => startTrial(source),
    onSuccess: (started) => {
      queryClient.setQueryData(trialQuery(source, started.id).queryKey, started);
      setTrial(started.id);
      void queryClient.invalidateQueries({ queryKey: ['labs', source.kind === 'library' ? 'library' : 'lab'] });
    },
    onError: (error) => {
      show(`The trial could not start: ${error.message}`, 'err');
    },
  });
  return (
    <Panel
      title="Try this lab"
      actions={
        <Button
          variant={primary ? 'primary' : 'secondary'}
          disabled={start.isPending}
          onClick={() => {
            start.mutate();
          }}
        >
          {trial === null ? 'Try this lab' : 'Try again'}
        </Button>
      }
    >
      <div className="flex flex-col gap-3">
        <p className="text-sm text-muted">
          Opens the lab as students will see it and runs the solution against the hidden checks. Trials are never counted as grades and never appear in reports. The
          history records who ran each one.
        </p>
        {trial === null ? null : <Running source={source} trial={trial} />}
      </div>
    </Panel>
  );
}

export function TrialHistory({ trials }: { trials: readonly LabTrialEntry[] }) {
  if (trials.length === 0) {
    return null;
  }
  return (
    <Panel title="Trial runs">
      <ul className="flex flex-col gap-2 text-sm text-text">
        {trials.map((entry, index) => (
          <li key={String(index)}>
            {`Version ${String(entry.version)}, tried by ${entry.by ?? 'someone no longer in the studio'} ${formatMoment(entry.at)}: ${trialStateLabels[entry.state].toLowerCase()}`}
          </li>
        ))}
      </ul>
    </Panel>
  );
}
