import { useQueries } from '@tanstack/react-query';
import type { ReactNode } from 'react';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { Pill } from '../../ui/Pill';
import { LoadingState } from '../../ui/states';
import {
  alertsQuery,
  programsQuery,
  serversQuery,
  troubled,
  type ClusterAlert,
  type ClusterPrograms,
  type ClusterServer,
} from './api';
import { Row, Rows } from './Rows';

interface Finding {
  bad: boolean;
  label: string;
  note: string;
}

const namesShown = 2;

function some(names: readonly string[]) {
  const more = names.length - namesShown;
  return `${names.slice(0, namesShown).join(', ')}${more > 0 ? ` and ${String(more)} more` : ''}`;
}

function serverFinding(servers: readonly ClusterServer[]): Finding {
  const silent = servers.filter((server) => !server.ready);
  const warned = servers.filter((server) => server.ready && server.warnings.length > 0);
  const paused = servers.filter((server) => server.ready && !server.takes_new_work);
  const notes = [
    silent.length === 0 ? null : `Not answering: ${some(silent.map((server) => server.name))}.`,
    warned.length === 0 ? null : `With warnings: ${some(warned.map((server) => server.name))}.`,
    paused.length === 0 ? null : `Paused: ${some(paused.map((server) => server.name))}.`,
  ].filter((note) => note !== null);
  const troubles = silent.length + warned.length;
  return {
    bad: troubles > 0,
    label: troubles > 0 ? `${String(troubles)} to check` : 'All answering',
    note: notes.length === 0 ? `${String(servers.length)} in the cluster.` : notes.join(' '),
  };
}

function programFinding({ programs, services }: ClusterPrograms): Finding {
  const stuck = programs.filter(troubled);
  const short = services.filter((service) => service.ready < service.wanted);
  const count = stuck.length + short.length;
  return {
    bad: count > 0,
    label: count > 0 ? `${String(count)} in trouble` : 'All healthy',
    note:
      count > 0
        ? `${some([...stuck, ...short].map((each) => each.name))}.`
        : `${String(programs.length)} programs in the studio's spaces.`,
  };
}

function alertFinding(alerts: readonly ClusterAlert[]): Finding {
  const first = alerts.find((alert) => alert.severity === 'critical') ?? alerts[0];
  return {
    bad: alerts.length > 0,
    label: alerts.length > 0 ? `${String(alerts.length)} firing` : 'None firing',
    note:
      first === undefined
        ? 'Nothing needs attention.'
        : `${first.summary ?? first.name}${alerts.length > 1 ? ` And ${String(alerts.length - 1)} more.` : ''}`,
  };
}

interface Check {
  title: string;
  to: string;
  open: string;
  pending: boolean;
  found: Finding | null;
}

function checkRow(check: Check, first: boolean): ReactNode {
  const { found } = check;
  return (
    <Row
      key={check.title}
      title={check.title}
      note={found?.note ?? (check.pending ? 'Checking now.' : 'This could not be read from the cluster.')}
      status={
        found === null ? (
          <Pill>{check.pending ? 'Checking' : 'Not known'}</Pill>
        ) : (
          <Pill tone={found.bad ? 'err' : 'ok'}>{found.label}</Pill>
        )
      }
      actions={
        <ButtonLink variant={first ? 'primary' : 'secondary'} to={check.to}>
          {check.open}
        </ButtonLink>
      }
    />
  );
}

export function HealthSummary() {
  const [servers, programs, alerts] = useQueries({ queries: [serversQuery, programsQuery, alertsQuery] });
  if (servers.isPending && programs.isPending && alerts.isPending) {
    return <LoadingState label="Checking the cluster" />;
  }
  if (servers.isError && programs.isError && alerts.isError) {
    return (
      <QueryStatus query={servers} loading="Checking the cluster" failure="The cluster could not be checked">
        {() => null}
      </QueryStatus>
    );
  }
  const checks: Check[] = [
    {
      title: 'Programs',
      to: '/clusterops/problems',
      open: 'See programs',
      pending: programs.isPending,
      found: programs.data === undefined ? null : programFinding(programs.data),
    },
    {
      title: 'Servers',
      to: '/clusterops/servers',
      open: 'See servers',
      pending: servers.isPending,
      found: servers.data === undefined ? null : serverFinding(servers.data),
    },
    {
      title: 'Alerts',
      to: '/clusterops/alerts',
      open: 'See alerts',
      pending: alerts.isPending,
      found: alerts.data === undefined ? null : alertFinding(alerts.data),
    },
  ];
  const firstBad = checks.findIndex((check) => check.found?.bad === true);
  return <Rows label="Cluster health">{checks.map((check, index) => checkRow(check, index === firstBad))}</Rows>;
}
