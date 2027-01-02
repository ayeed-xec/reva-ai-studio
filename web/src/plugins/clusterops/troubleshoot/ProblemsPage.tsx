import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { QueryStatus } from '../../../shell/QueryStatus';
import { Button, ButtonLink } from '../../../ui/Button';
import { PageHead } from '../../../ui/PageHead';
import { Panel } from '../../../ui/Panel';
import { Pill } from '../../../ui/Pill';
import { EmptyState } from '../../../ui/states';
import { UpdatedAgo } from '../../../ui/UpdatedAgo';
import { ChangePanel } from '../actions/ChangePanel';
import {
  healthWords,
  programsQuery,
  troubled,
  type ClusterAction,
  type ClusterProgram,
  type ClusterService,
} from '../api';
import { ConsoleLinks } from '../ConsoleLinks';
import { Row, Rows } from '../Rows';

function restartCount(count: number) {
  return count === 0 ? 'No restarts' : count === 1 ? '1 restart' : `${String(count)} restarts`;
}

function ProgramRow({ program, first }: { program: ClusterProgram; first: boolean }) {
  return (
    <Row
      title={<span className="font-mono text-sm break-all">{program.name}</span>}
      note={
        <>
          {program.problem === null ? null : <span className="block text-text">{program.problem}</span>}
          {`In the ${program.namespace} space`}
        </>
      }
      status={<Pill tone={healthWords[program.health].tone}>{healthWords[program.health].label}</Pill>}
      facts={restartCount(program.restarts)}
      actions={
        <ButtonLink
          size="sm"
          variant={first ? 'primary' : 'secondary'}
          to={`/clusterops/problems/${program.namespace}/${program.name}`}
          aria-label={`Open ${program.name}`}
        >
          {troubled(program) ? 'See why' : 'Open'}
        </ButtonLink>
      }
    />
  );
}

function Programs({ programs }: { programs: readonly ClusterProgram[] }) {
  const [showHealthy, setShowHealthy] = useState(false);
  const stuck = programs.filter(troubled);
  const healthy = programs.filter((program) => !troubled(program));
  if (programs.length === 0) {
    return (
      <EmptyState
        title="No programs are running in the studio's spaces"
        detail="Check the Spaces page to see which spaces the studio looks after."
        action={<ButtonLink to="/clusterops/spaces">Open spaces</ButtonLink>}
      />
    );
  }
  return (
    <Panel
      title={stuck.length === 0 ? 'No program is in trouble' : 'Needs attention'}
      flush={stuck.length > 0 || showHealthy}
      actions={
        healthy.length === 0 ? undefined : (
          <Button
            size="sm"
            aria-expanded={showHealthy}
            onClick={() => {
              setShowHealthy(!showHealthy);
            }}
          >
            {showHealthy ? 'Hide healthy programs' : `Show healthy programs (${String(healthy.length)})`}
          </Button>
        )
      }
    >
      {stuck.length === 0 && !showHealthy ? (
        <p className="text-sm text-muted">Every program in the studio&apos;s spaces is healthy.</p>
      ) : null}
      {stuck.length === 0 ? null : (
        <Rows label="Programs in trouble">
          {stuck.map((program, index) => (
            <ProgramRow key={`${program.namespace}/${program.name}`} program={program} first={index === 0} />
          ))}
        </Rows>
      )}
      {showHealthy ? (
        <div className={stuck.length === 0 ? undefined : 'border-t border-line/70'}>
          <Rows label="Healthy programs">
            {healthy.map((program) => (
              <ProgramRow key={`${program.namespace}/${program.name}`} program={program} first={false} />
            ))}
          </Rows>
        </div>
      ) : null}
    </Panel>
  );
}

function ServiceRow({ service, onRestart }: { service: ClusterService; onRestart: () => void }) {
  return (
    <Row
      title={<span className="font-mono text-sm break-all">{service.name}</span>}
      note={`In the ${service.namespace} space`}
      status={
        <Pill tone={service.ready >= service.wanted ? 'ok' : 'warn'}>
          {`${String(service.ready)} of ${String(service.wanted)} ready`}
        </Pill>
      }
      actions={
        <Button size="sm" aria-label={`Restart ${service.name}`} onClick={onRestart}>
          Restart
        </Button>
      }
    />
  );
}

export default function ProblemsPage() {
  const programs = useQuery(programsQuery);
  const [change, setChange] = useState<ClusterAction | null>(null);
  return (
    <>
      <PageHead
        title="Fix a problem"
        subtitle="Open a program to see why it is stuck and read its log."
        actions={<UpdatedAgo at={programs.dataUpdatedAt} />}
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
            <Programs programs={found.programs} />
            {found.services.length === 0 ? (
              <p className="text-sm text-muted">
                No services run in the studio&apos;s spaces. Services such as the model routers appear here once they are
                deployed.
              </p>
            ) : (
              <Panel title="Services" flush>
                <Rows label="Services">
                  {found.services.map((service) => (
                    <ServiceRow
                      key={`${service.namespace}/${service.name}`}
                      service={service}
                      onRestart={() => {
                        setChange({ kind: 'restart_service', namespace: service.namespace, service: service.name });
                      }}
                    />
                  ))}
                </Rows>
              </Panel>
            )}
          </>
        )}
      </QueryStatus>
    </>
  );
}
