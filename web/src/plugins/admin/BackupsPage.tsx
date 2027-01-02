import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { Kpi, KpiRow } from '../../ui/Kpi';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Pill, type PillTone } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { backupsQuery, type BackupRun, type Backups } from './api';
import { formatMoment } from './people';

const GIB = 1024 ** 3;
const MIB = 1024 ** 2;
const KIB = 1024;

function size(bytes: number | null) {
  if (bytes === null) {
    return 'None';
  }
  if (bytes >= GIB) {
    return `${(bytes / GIB).toFixed(1)} GB`;
  }
  if (bytes >= MIB) {
    return `${(bytes / MIB).toFixed(1)} MB`;
  }
  return `${String(Math.ceil(bytes / KIB))} KB`;
}

function count(value: number | null) {
  return value === null ? 'None' : value.toLocaleString('en-IN');
}

function took(run: BackupRun) {
  const minutes = Math.round((new Date(run.finished_at).getTime() - new Date(run.started_at).getTime()) / 60_000);
  return minutes < 1 ? 'Under a minute' : `${String(minutes)} min`;
}

const outcomes: Record<BackupRun['outcome'], { label: string; tone: PillTone }> = {
  succeeded: { label: 'Succeeded', tone: 'ok' },
  failed: { label: 'Failed', tone: 'err' },
};

const copies: Record<NonNullable<BackupRun['copy']>, { label: string; tone: PillTone }> = {
  succeeded: { label: 'Copied and checked', tone: 'ok' },
  failed: { label: 'Copy failed', tone: 'err' },
};

function copyLabel(run: BackupRun) {
  return run.copy === null ? 'Not set up' : copies[run.copy].label;
}

function problems(run: BackupRun) {
  const lines = [
    run.error,
    run.copy_error === null ? null : `The second copy was not made: ${run.copy_error}`,
    run.archive_removed ? 'This archive has been removed to make room for newer backups.' : null,
  ].filter((line) => line !== null);
  return lines.length === 0 ? null : lines.map((line) => <p key={line}>{line}</p>);
}

function Warning({ text }: { text: string }) {
  return (
    <p role="alert" className="rounded-box bg-err-bg px-4 py-3 text-sm font-medium text-err">
      {text}. Ask IT to check the studio-backup job on the cluster.
    </p>
  );
}

function LastBackup({ last }: { last: BackupRun | null }) {
  return (
    <section aria-labelledby="last-backup" className="flex flex-col gap-3">
      <h2 id="last-backup" className="text-md font-medium tracking-tight text-ink">
        Last successful backup
      </h2>
      {last === null ? (
        <p className="text-sm text-muted">No backup has succeeded yet.</p>
      ) : (
        <KpiRow>
          <Kpi label="Finished" value={formatMoment(last.finished_at)} />
          <Kpi label="Size" value={size(last.size_bytes)} />
          <Kpi label="Database tables" value={count(last.table_count)} />
          <Kpi label="Files" value={count(last.file_count)} />
          <Kpi label="Second copy off the cluster" value={copyLabel(last)} />
        </KpiRow>
      )}
    </section>
  );
}

function RecentRuns({ runs }: { runs: readonly BackupRun[] }) {
  return (
    <Panel title="Recent runs" flush>
      <Table
        caption="Recent backup runs"
        rows={runs}
        rowKey={(run) => run.id}
        detail={problems}
        columns={[
          {
            header: 'Started',
            cell: (run) => (
              <span className="flex flex-col gap-0.5">
                <span className="text-ink">{formatMoment(run.started_at)}</span>
                <span className="text-xs text-muted">{took(run)}</span>
              </span>
            ),
          },
          {
            header: 'Outcome',
            cell: (run) => <Pill tone={outcomes[run.outcome].tone}>{outcomes[run.outcome].label}</Pill>,
          },
          {
            header: 'Archive',
            cell: (run) =>
              run.archive_name === null ? (
                'None'
              ) : (
                <span className="flex flex-col gap-0.5">
                  <span>{size(run.size_bytes)}</span>
                  <span className="font-mono text-xs break-all text-muted">{run.archive_name}</span>
                </span>
              ),
          },
          {
            header: 'Second copy',
            cell: (run) =>
              run.copy === null ? 'Not set up' : <Pill tone={copies[run.copy].tone}>{copies[run.copy].label}</Pill>,
          },
        ]}
      />
    </Panel>
  );
}

function BackupsView({ view }: { view: Backups }) {
  const never = view.last_success === null && view.runs.length === 0;
  return (
    <div className="flex flex-col gap-8">
      {view.warning === null ? null : <Warning text={view.warning} />}
      {never ? (
        <EmptyState title="No backup has run yet" detail="The first nightly backup appears here when it finishes." />
      ) : (
        <LastBackup last={view.last_success} />
      )}
      {view.runs.length === 0 ? null : <RecentRuns runs={view.runs} />}
    </div>
  );
}

export default function BackupsPage() {
  const backups = useQuery(backupsQuery);
  return (
    <>
      <PageHead
        title="Backups"
        subtitle="The database, files and settings are saved every night. Backups hold secrets, so only IT can restore one, on the server."
      />
      <QueryStatus query={backups} loading="Loading the backups" failure="The backups could not be loaded">
        {(view) => <BackupsView view={view} />}
      </QueryStatus>
    </>
  );
}
