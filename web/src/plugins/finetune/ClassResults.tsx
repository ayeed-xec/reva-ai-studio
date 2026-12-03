import { AreaChart } from '../../ui/AreaChart';
import { Panel } from '../../ui/Panel';
import { EmptyState } from '../../ui/states';
import { clockTime, type QueuePlace, type RunDetail, type RunReport } from './api';

function ahead(count: number) {
  if (count === 0) {
    return 'Your run is next in the class queue.';
  }
  return `${String(count)} ${count === 1 ? 'run is' : 'runs are'} ahead of yours in the class queue.`;
}

export function QueueNotice({ place }: { place: QueuePlace | null }) {
  return (
    <p role="status" className="rounded-box border border-line bg-info-bg px-3 py-2 text-sm text-info">
      {place === null
        ? 'Your run is waiting for a share of the class GPU.'
        : `${ahead(place.ahead)} It should start at about ${clockTime(place.expected_start)}; a lab window for another batch can move it later.`}
    </p>
  );
}

export function ClassLimits({ run }: { run: RunDetail }) {
  if (run.time_limit_minutes === null || run.reserved_mib === null) {
    return null;
  }
  return (
    <p className="text-sm text-muted">
      This run may use {(run.reserved_mib / 1024).toFixed(1)} GB of GPU memory and {String(run.time_limit_minutes)}{' '}
      minutes; it stops at the limit and keeps what it learned so far.
    </p>
  );
}

function LossCurve({ report }: { report: RunReport }) {
  const points = report.loss;
  const first = points.at(0);
  const last = points.at(-1);
  if (first === undefined || last === undefined) {
    return <EmptyState title="No loss recorded" detail="The run finished before its first training step." />;
  }
  return (
    <AreaChart
      label="Training loss by step"
      layers={[
        {
          name: 'Loss',
          series: points.map((point) => [point.step, point.loss] as const),
          tone: 'brand',
          format: (value) => value.toFixed(3),
          fit: 'tight',
        },
      ]}
      start={first.step}
      end={last.step}
      formatTime={(step) => `step ${String(Math.round(step))}`}
    />
  );
}

export function RunResults({ report }: { report: RunReport | null }) {
  if (report === null) {
    return (
      <Panel title="Results">
        <EmptyState
          title="No results yet"
          detail="When the run finishes, its loss curve and a sample answer from the trained model appear here."
        />
      </Panel>
    );
  }
  return (
    <div className="grid grid-cols-[repeat(auto-fit,minmax(380px,1fr))] gap-4">
      <Panel title="Training loss">
        <LossCurve report={report} />
      </Panel>
      <Panel title="Sample answer">
        {report.sample === null ? (
          <EmptyState title="No sample answer" detail="The run did not get far enough to answer a question." />
        ) : (
          <dl className="flex flex-col gap-2 text-sm">
            <dt className="font-medium">Question from your dataset</dt>
            <dd className="whitespace-pre-wrap font-mono">{report.sample.prompt}</dd>
            <dt className="font-medium">The trained model answered</dt>
            <dd className="whitespace-pre-wrap font-mono">{report.sample.answer}</dd>
          </dl>
        )}
      </Panel>
    </div>
  );
}
