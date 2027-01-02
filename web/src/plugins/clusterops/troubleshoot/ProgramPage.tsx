import { useQuery } from '@tanstack/react-query';
import { useParams } from 'react-router';
import { QueryStatus } from '../../../shell/QueryStatus';
import { ButtonLink } from '../../../ui/Button';
import { PageHead } from '../../../ui/PageHead';
import { Panel } from '../../../ui/Panel';
import { Pill } from '../../../ui/Pill';
import { healthWords, programQuery, type ClusterContainer, type ClusterEvent } from '../api';
import { ConsoleLinks } from '../ConsoleLinks';
import { Row, Rows } from '../Rows';
import { ProgramLog } from './ProgramLog';

function PartRow({ part }: { part: ClusterContainer }) {
  return (
    <Row
      title={<span className="font-mono text-sm break-all">{part.name}</span>}
      note={
        <>
          {part.waiting_because === null ? null : (
            <span className="block text-text">{`Waiting because: ${part.waiting_because}`}</span>
          )}
          {part.last_stop_because === null ? 'Has not stopped' : `Last stopped because: ${part.last_stop_because}`}
        </>
      }
      status={part.ready ? <Pill tone="ok">Ready</Pill> : <Pill tone="warn">Not ready</Pill>}
      facts={`${String(part.restarts)} ${part.restarts === 1 ? 'restart' : 'restarts'}`}
    />
  );
}

export default function ProgramPage() {
  const { namespace = '', name = '' } = useParams();
  const program = useQuery(programQuery(namespace, name));
  return (
    <>
      <PageHead
        title={name}
        subtitle={`In the ${namespace} space`}
        actions={<ButtonLink to="/clusterops/problems">Back to all programs</ButtonLink>}
      />
      <ConsoleLinks />
      <QueryStatus query={program} loading="Loading the program" failure="The program could not be loaded">
        {(detail) => (
          <>
            <section
              aria-label="What is going on"
              className="flex flex-col items-start gap-3 rounded-lg bg-bg px-6 py-5 shadow-cell"
            >
              <Pill tone={healthWords[detail.health].tone}>{healthWords[detail.health].label}</Pill>
              <p className="max-w-[70ch] text-md text-ink">
                {detail.problem ?? (detail.server === null ? 'It has no server yet.' : `It runs on ${detail.server}.`)}
              </p>
            </section>
            {detail.events.length === 0 ? (
              <p className="text-sm text-muted">
                Nothing happened recently. The cluster keeps events for about an hour. Read the log below for older
                clues.
              </p>
            ) : (
              <Panel title="What happened recently" flush>
                <ol aria-label="Recent events" className="divide-y divide-line/70">
                  {detail.events.map((event: ClusterEvent, index) => (
                    <li
                      key={`${event.reason}-${String(index)}`}
                      className="grid gap-x-4 gap-y-1 px-6 py-4 text-sm sm:grid-cols-[6rem_minmax(0,1fr)_auto]"
                    >
                      <span>
                        <Pill tone={event.warning ? 'warn' : 'neutral'}>{event.warning ? 'Warning' : 'Note'}</Pill>
                      </span>
                      <span className="flex min-w-0 flex-col gap-1">
                        <span className="text-base font-medium text-ink">{event.explanation ?? event.reason}</span>
                        <span className="font-mono text-xs break-words text-muted">{event.message}</span>
                      </span>
                      {event.times > 1 ? <span className="text-muted">{`${String(event.times)} times`}</span> : null}
                    </li>
                  ))}
                </ol>
              </Panel>
            )}
            {detail.containers.length === 0 ? null : (
              <Panel title="Its parts" flush>
                <Rows label={`Parts of ${name}`}>
                  {detail.containers.map((part) => (
                    <PartRow key={part.name} part={part} />
                  ))}
                </Rows>
              </Panel>
            )}
            <ProgramLog namespace={namespace} name={name} />
          </>
        )}
      </QueryStatus>
    </>
  );
}
