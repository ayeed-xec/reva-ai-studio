import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../../shell/QueryStatus';
import { PageHead } from '../../../ui/PageHead';
import { Panel } from '../../../ui/Panel';
import { EmptyState } from '../../../ui/states';
import { runbooksQuery } from '../api';
import { ConsoleLinks } from '../ConsoleLinks';
import { Rows } from '../Rows';
import { RunCard } from './RunCard';
import { StartRun } from './StartRun';

export default function RunbooksPage() {
  const runbooks = useQuery(runbooksQuery);
  return (
    <>
      <PageHead
        title="Runbooks"
        subtitle="Guides for work done on the servers themselves. Mark each step done so others see where it stands."
      />
      <ConsoleLinks />
      <QueryStatus query={runbooks} loading="Loading the runbooks" failure="The runbooks could not be loaded">
        {(list) => {
          const open = list.runs.filter((run) => run.next_step !== null);
          const finished = list.runs.filter((run) => run.next_step === null);
          return (
            <>
              {open.length === 0 ? null : (
                <Panel title="In progress" flush>
                  <Rows label="Runbooks in progress">
                    {open.map((run, index) => (
                      <RunCard key={run.id} run={run} first={index === 0} />
                    ))}
                  </Rows>
                </Panel>
              )}
              {list.runbooks.length === 0 ? null : (
                <Panel title="Start a runbook" flush>
                  <Rows label="Runbooks">
                    {list.runbooks.map((runbook) => (
                      <StartRun key={runbook.id} runbook={runbook} />
                    ))}
                  </Rows>
                </Panel>
              )}
              {finished.length === 0 ? null : (
                <Panel title="Finished" flush>
                  <Rows label="Finished runbooks">
                    {finished.map((run) => (
                      <RunCard key={run.id} run={run} first={false} />
                    ))}
                  </Rows>
                </Panel>
              )}
              {list.runbooks.length === 0 && list.runs.length === 0 ? (
                <EmptyState title="No runbooks yet" detail="Runbooks appear here once the studio has them." />
              ) : null}
            </>
          );
        }}
      </QueryStatus>
    </>
  );
}
