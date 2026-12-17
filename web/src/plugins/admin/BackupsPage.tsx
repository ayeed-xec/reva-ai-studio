import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { Kpi, KpiRow } from '../../ui/Kpi';
import { PageHead } from '../../ui/PageHead';
import { Pill, type PillTone } from '../../ui/Pill';
import { Table } from '../../ui/Table';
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

const headingClass = 'mt-6 mb-2 text-base font-semibold text-ink';

function BackupsView({ view }: { view: Backups }) {
  const last = view.last_success;
  return (
    <>
      {view.warning === null ? null : (
        <p role="alert" className="mt-4 rounded-box bg-err-bg px-3 py-2 text-sm font-semibold text-err">
          {view.warning}. Ask IT to check the studio-backup job on the cluster.
        </p>
      )}
      <section aria-labelledby="last-backup">
        <h2 id="last-backup" className={headingClass}>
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
      <section aria-labelledby="recent-backups">
        <h2 id="recent-backups" className={headingClass}>
          Recent runs
        </h2>
        {view.runs.length === 0 ? (
          <p className="text-sm text-muted">No backup has run yet.</p>
        ) : (
          <Table
            caption="Recent backup runs"
            rows={view.runs}
            rowKey={(run) => run.id}
            detail={problems}
            columns={[
              { header: 'Started', cell: (run) => formatMoment(run.started_at) },
              { header: 'Took', cell: took },
              {
                header: 'Outcome',
                cell: (run) => <Pill tone={outcomes[run.outcome].tone}>{outcomes[run.outcome].label}</Pill>,
              },
              { header: 'Size', cell: (run) => size(run.size_bytes), numeric: true },
              {
                header: 'Archive',
                cell: (run) => <span className="font-mono text-xs">{run.archive_name ?? 'None'}</span>,
              },
              {
                header: 'Second copy',
                cell: (run) =>
                  run.copy === null ? (
                    'Not set up'
                  ) : (
                    <Pill tone={copies[run.copy].tone}>{copies[run.copy].label}</Pill>
                  ),
              },
            ]}
          />
        )}
      </section>
    </>
  );
}

export default function BackupsPage() {
  const backups = useQuery(backupsQuery);
  return (
    <>
      <PageHead
        title="Backups"
        subtitle="The nightly backup of the database, the files and the settings. Backups hold secrets, so they stay on the server: IT restores one from there, not from this page."
      />
      <QueryStatus query={backups} loading="Loading the backups" failure="The backups could not be loaded">
        {(view) => <BackupsView view={view} />}
      </QueryStatus>
    </>
  );
}
