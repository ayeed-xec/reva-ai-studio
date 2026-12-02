import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { Link } from 'react-router';
import { QueryStatus } from '../../../shell/QueryStatus';
import { Button } from '../../../ui/Button';
import { PageHead } from '../../../ui/PageHead';
import { Panel } from '../../../ui/Panel';
import { Pill } from '../../../ui/Pill';
import { Table } from '../../../ui/Table';
import { EmptyState } from '../../../ui/states';
import { ChangePanel } from '../actions/ChangePanel';
import { healthWords, programsQuery, type ClusterAction, type ClusterProgram, type ClusterService } from '../api';
import { ConsoleLinks } from '../ConsoleLinks';

const programColumns = [
  {
    header: 'Program',
    cell: (program: ClusterProgram) => (
      <Link to={`/clusterops/problems/${program.namespace}/${program.name}`}>{program.name}</Link>
    ),
  },
  { header: 'Space', cell: (program: ClusterProgram) => program.namespace },
  {
    header: 'Status',
    cell: (program: ClusterProgram) => (
      <Pill tone={healthWords[program.health].tone}>{healthWords[program.health].label}</Pill>
    ),
  },
  { header: 'What is wrong', cell: (program: ClusterProgram) => program.problem ?? 'Nothing' },
  { header: 'Restarts', cell: (program: ClusterProgram) => String(program.restarts), numeric: true },
];

export default function ProblemsPage() {
  const programs = useQuery(programsQuery);
  const [change, setChange] = useState<ClusterAction | null>(null);
  const serviceColumns = [
    { header: 'Service', cell: (service: ClusterService) => service.name },
    { header: 'Space', cell: (service: ClusterService) => service.namespace },
    {
      header: 'Copies ready',
      cell: (service: ClusterService) => (
        <Pill tone={service.ready >= service.wanted ? 'ok' : 'warn'}>
          {`${String(service.ready)} of ${String(service.wanted)}`}
        </Pill>
      ),
    },
    {
      header: 'Fix',
      cell: (service: ClusterService) => (
        <Button
          aria-label={`Restart ${service.name}`}
          onClick={() => {
            setChange({ kind: 'restart_service', namespace: service.namespace, service: service.name });
          }}
        >
          Restart
        </Button>
      ),
    },
  ];
  return (
    <>
      <PageHead
        title="Fix a problem"
        subtitle="Programs that are stuck or crashing come first. Open one to see why, in plain words, and read its log."
      />
      <ConsoleLinks />
      {change === null ? null : (
        <ChangePanel
          action={change}
          onClose={() => {
            setChange(null);
          }}
        />
      )}
      <QueryStatus query={programs} loading="Loading the programs" failure="The programs could not be loaded">
        {(found) => (
          <>
            <Panel title="Programs" flush={found.programs.length > 0}>
              {found.programs.length === 0 ? (
                <EmptyState
                  title="No programs are running in the studio's spaces"
                  detail="Check the Spaces page to see which spaces the studio looks after."
                />
              ) : (
                <Table
                  caption="Programs"
                  columns={programColumns}
                  rows={found.programs}
                  rowKey={(program) => `${program.namespace}/${program.name}`}
                />
              )}
            </Panel>
            <Panel title="Services" flush={found.services.length > 0}>
              {found.services.length === 0 ? (
                <EmptyState
                  title="No services run in the studio's spaces"
                  detail="Services such as the model routers appear here once they are deployed."
                />
              ) : (
                <Table
                  caption="Services"
                  columns={serviceColumns}
                  rows={found.services}
                  rowKey={(service) => `${service.namespace}/${service.name}`}
                />
              )}
            </Panel>
          </>
        )}
      </QueryStatus>
    </>
  );
}
