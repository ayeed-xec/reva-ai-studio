import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../../shell/QueryStatus';
import { PageHead } from '../../../ui/PageHead';
import { Panel } from '../../../ui/Panel';
import { Pill } from '../../../ui/Pill';
import { Table } from '../../../ui/Table';
import { EmptyState } from '../../../ui/states';
import { alertsQuery, checksQuery, linksQuery, type ClusterAlert, type ClusterCheck } from '../api';
import { ConsoleLinks } from '../ConsoleLinks';
import { formatDateTime } from '../../../ui/formatDate';

const linkClass =
  'inline-flex h-8 items-center rounded-box border border-line-strong bg-bg px-3 text-sm font-medium text-ink no-underline hover:bg-hover';

const alertColumns = [
  { header: 'Alert', cell: (alert: ClusterAlert) => alert.name },
  {
    header: 'How serious',
    cell: (alert: ClusterAlert) => (
      <Pill tone={alert.severity === 'critical' ? 'err' : 'warn'}>{alert.severity ?? 'Not stated'}</Pill>
    ),
  },
  { header: 'What it says', cell: (alert: ClusterAlert) => alert.summary ?? 'No description' },
  { header: 'Since', cell: (alert: ClusterAlert) => (alert.since === null ? 'Unknown' : formatDateTime(alert.since)) },
];

const checkColumns = [
  { header: 'Source', cell: (check: ClusterCheck) => check.source },
  { header: 'Answering', cell: (check: ClusterCheck) => String(check.answering), numeric: true },
  {
    header: 'Silent',
    cell: (check: ClusterCheck) => (check.silent === 0 ? 'None' : <Pill tone="err">{`${String(check.silent)} silent`}</Pill>),
  },
  { header: 'Last error', cell: (check: ClusterCheck) => check.last_error ?? 'None' },
];

export default function AlertsPage() {
  const alerts = useQuery(alertsQuery);
  const checks = useQuery(checksQuery);
  const links = useQuery(linksQuery);
  return (
    <>
      <PageHead
        title="Alerts and dashboards"
        subtitle="Alerts firing in the cluster now, and whether monitoring still hears from every source."
        actions={
          links.data === undefined ? undefined : (
            <>
              <a className={linkClass} href={links.data.grafana} target="_blank" rel="noreferrer">
                Open Grafana dashboards
              </a>
              <a className={linkClass} href={links.data.alertmanager} target="_blank" rel="noreferrer">
                Open Alertmanager
              </a>
              <a className={linkClass} href={links.data.prometheus} target="_blank" rel="noreferrer">
                Open Prometheus
              </a>
            </>
          )
        }
      />
      <ConsoleLinks />
      <Panel title="Firing now" flush={alerts.data !== undefined && alerts.data.length > 0}>
        <QueryStatus query={alerts} loading="Loading the alerts" failure="The alerts could not be loaded">
          {(list) =>
            list.length === 0 ? (
              <EmptyState
                title="No alerts are firing"
                detail="Nothing needs attention now. Open the Grafana dashboards to look at trends."
              />
            ) : (
              <Table caption="Firing alerts" columns={alertColumns} rows={list} rowKey={(alert) => `${alert.name}-${alert.since ?? ''}-${alert.summary ?? ''}`} />
            )
          }
        </QueryStatus>
      </Panel>
      <Panel title="Monitoring sources" flush={checks.data !== undefined && checks.data.length > 0}>
        <QueryStatus query={checks} loading="Loading the monitoring sources" failure="The monitoring sources could not be loaded">
          {(list) =>
            list.length === 0 ? (
              <EmptyState
                title="Monitoring collects from no sources"
                detail="Ask the cluster administrator to check that Rancher monitoring is installed."
              />
            ) : (
              <Table caption="Monitoring sources" columns={checkColumns} rows={list} rowKey={(check) => check.source} />
            )
          }
        </QueryStatus>
      </Panel>
    </>
  );
}
