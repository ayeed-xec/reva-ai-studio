import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../../shell/QueryStatus';
import { PageHead } from '../../../ui/PageHead';
import { Panel } from '../../../ui/Panel';
import { EmptyState } from '../../../ui/states';
import { runbooksQuery } from '../api';
import { ConsoleLinks } from '../ConsoleLinks';
import { RunCard } from './RunCard';
import { StartRun } from './StartRun';

export default function RunbooksPage() {
  const runbooks = useQuery(runbooksQuery);
  return (
    <>
      <PageHead
        title="Runbooks"
        subtitle="Step-by-step guides for work done on the servers themselves. Start one, then mark each step done so others can see where it stands."
      />
      <ConsoleLinks />
      <QueryStatus query={runbooks} loading="Loading the runbooks" failure="The runbooks could not be loaded">
        {(list) => (
          <>
            <Panel title="In progress and finished">
              {list.runs.length === 0 ? (
                <EmptyState title="No runbook has been started" detail="Pick a runbook below and start it." />
              ) : (
                <ul className="flex flex-col gap-3">
                  {list.runs.map((run) => (
                    <RunCard key={run.id} run={run} />
                  ))}
                </ul>
              )}
            </Panel>
            {list.runbooks.map((runbook) => (
              <StartRun key={runbook.id} runbook={runbook} />
            ))}
          </>
        )}
      </QueryStatus>
    </>
  );
}
