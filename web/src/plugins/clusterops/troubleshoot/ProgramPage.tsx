import { useQuery } from '@tanstack/react-query';
import { useParams } from 'react-router';
import { QueryStatus } from '../../../shell/QueryStatus';
import { ButtonLink } from '../../../ui/Button';
import { PageHead } from '../../../ui/PageHead';
import { Panel } from '../../../ui/Panel';
import { Pill } from '../../../ui/Pill';
import { Table } from '../../../ui/Table';
import { EmptyState } from '../../../ui/states';
import { healthWords, programQuery, type ClusterContainer, type ClusterEvent } from '../api';
import { ConsoleLinks } from '../ConsoleLinks';
import { ProgramLog } from './ProgramLog';

const partColumns = [
  { header: 'Part', cell: (part: ClusterContainer) => part.name },
  { header: 'Ready', cell: (part: ClusterContainer) => (part.ready ? 'Yes' : 'No') },
  { header: 'Restarts', cell: (part: ClusterContainer) => String(part.restarts), numeric: true },
  { header: 'Waiting because', cell: (part: ClusterContainer) => part.waiting_because ?? 'Not waiting' },
  { header: 'Last stopped because', cell: (part: ClusterContainer) => part.last_stop_because ?? 'Has not stopped' },
];

export default function ProgramPage() {
  const { namespace = '', name = '' } = useParams();
  const program = useQuery(programQuery(namespace, name));
  return (
    <>
      <PageHead
        title={name}
        subtitle={`A program in the ${namespace} space.`}
        actions={<ButtonLink to="/clusterops/problems">Back to all programs</ButtonLink>}
      />
      <ConsoleLinks />
      <QueryStatus query={program} loading="Loading the program" failure="The program could not be loaded">
        {(detail) => (
          <>
            <Panel title="What is going on">
              <p className="flex flex-wrap items-center gap-2 text-sm text-text">
                <Pill tone={healthWords[detail.health].tone}>{healthWords[detail.health].label}</Pill>
                {detail.problem ?? (detail.server === null ? 'It has no server yet.' : `It runs on ${detail.server}.`)}
              </p>
            </Panel>
            <Panel title="What happened recently" flush={detail.events.length > 0}>
              {detail.events.length === 0 ? (
                <EmptyState
                  title="Nothing happened recently"
                  detail="The cluster keeps events for about an hour. Read the log below for older clues."
                />
              ) : (
                <ol aria-label="Recent events" className="divide-y divide-line">
                  {detail.events.map((event: ClusterEvent, index) => (
                    <li key={`${event.reason}-${String(index)}`} className="flex flex-col gap-1 px-4 py-3 text-sm">
                      <span className="flex flex-wrap items-center gap-2">
                        <Pill tone={event.warning ? 'warn' : 'neutral'}>{event.warning ? 'Warning' : 'Note'}</Pill>
                        <span className="font-semibold text-ink">{event.explanation ?? event.reason}</span>
                        {event.times > 1 ? <span className="text-muted">{`${String(event.times)} times`}</span> : null}
                      </span>
                      <span className="font-mono text-xs text-muted">{event.message}</span>
                    </li>
                  ))}
                </ol>
              )}
            </Panel>
            {detail.containers.length === 0 ? null : (
              <Panel title="Its parts" flush>
                <Table caption={`Parts of ${name}`} columns={partColumns} rows={detail.containers} rowKey={(part) => part.name} />
              </Panel>
            )}
            <ProgramLog namespace={namespace} name={name} />
          </>
        )}
      </QueryStatus>
    </>
  );
}
