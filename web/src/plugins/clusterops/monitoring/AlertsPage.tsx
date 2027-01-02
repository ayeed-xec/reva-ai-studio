import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../../shell/QueryStatus';
import { buttonClass } from '../../../ui/Button';
import { PageHead } from '../../../ui/PageHead';
import { Panel } from '../../../ui/Panel';
import { Pill } from '../../../ui/Pill';
import { Table } from '../../../ui/Table';
import { EmptyState } from '../../../ui/states';
import { UpdatedAgo } from '../../../ui/UpdatedAgo';
import { alertsQuery, checksQuery, linksQuery, type ClusterAlert, type ClusterCheck } from '../api';
import { ConsoleLinks } from '../ConsoleLinks';
import { Row, Rows } from '../Rows';
import { formatDateTime } from '../../../ui/formatDate';

function severityWord(severity: string | null) {
  return severity === null ? 'Not stated' : `${severity.charAt(0).toUpperCase()}${severity.slice(1)}`;
}

function isCritical(alert: ClusterAlert) {
  return alert.severity === 'critical';
}

function AlertRow({ alert }: { alert: ClusterAlert }) {
  return (
    <Row
      title={alert.summary ?? 'No description'}
      code={alert.name}
      status={<Pill tone={isCritical(alert) ? 'err' : 'warn'}>{severityWord(alert.severity)}</Pill>}
      facts={alert.since === null ? 'Since an unknown time' : `Since ${formatDateTime(alert.since)}`}
    />
  );
}

const checkColumns = [
  {
    header: 'Source',
    cell: (check: ClusterCheck) => (
      <span className="flex flex-col gap-0.5">
        <span className="font-mono">{check.source}</span>
        {check.last_error === null ? null : (
          <span className="text-xs break-words text-muted">{`Last error: ${check.last_error}`}</span>
        )}
      </span>
    ),
  },
  { header: 'Answering', cell: (check: ClusterCheck) => String(check.answering), numeric: true },
  {
    header: 'Silent',
    cell: (check: ClusterCheck) => (check.silent === 0 ? 'None' : <Pill tone="err">{`${String(check.silent)} silent`}</Pill>),
  },
];

export default function AlertsPage() {
  const alerts = useQuery(alertsQuery);
  const checks = useQuery(checksQuery);
  const links = useQuery(linksQuery);
  return (
    <>
      <PageHead
        title="Alerts"
        subtitle="What is firing in the cluster now."
        actions={<UpdatedAgo at={alerts.dataUpdatedAt} />}
      />
      <ConsoleLinks />
      <QueryStatus query={alerts} loading="Loading the alerts" failure="The alerts could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <EmptyState title="No alerts are firing" detail="Open the Grafana dashboards to look at trends." />
          ) : (
            <Rows label="Firing alerts">
              {[...list.filter(isCritical), ...list.filter((alert) => !isCritical(alert))].map((alert) => (
                <AlertRow key={`${alert.name}-${alert.since ?? ''}-${alert.summary ?? ''}`} alert={alert} />
              ))}
            </Rows>
          )
        }
      </QueryStatus>
      {links.data === undefined ? null : (
        <nav aria-label="Dashboards" className="flex flex-wrap gap-2">
          <a className={buttonClass()} href={links.data.grafana} target="_blank" rel="noreferrer">
            Open Grafana dashboards
          </a>
          <a className={buttonClass()} href={links.data.alertmanager} target="_blank" rel="noreferrer">
            Open Alertmanager
          </a>
          <a className={buttonClass()} href={links.data.prometheus} target="_blank" rel="noreferrer">
            Open Prometheus
          </a>
        </nav>
      )}
      {alerts.isError && checks.isError ? null : (
      <Panel
        title="Monitoring sources"
        description="Whether monitoring still hears from every part of the cluster."
        flush={checks.data !== undefined && checks.data.length > 0}>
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
      )}
    </>
  );
}
