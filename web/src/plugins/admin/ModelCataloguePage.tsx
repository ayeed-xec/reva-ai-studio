import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { EmptyState } from '../../ui/states';
import { catalogueQuery, switchesQuery } from './api';
import { SwitchHistory } from './SwitchHistory';
import { SwitchRequestForm } from './SwitchRequestForm';
import { TierPanel } from './TierPanel';
import { WaitingSwitch } from './WaitingSwitch';

export default function ModelCataloguePage() {
  const catalogue = useQuery(catalogueQuery);
  const switches = useQuery(switchesQuery);
  return (
    <>
      <PageHead
        title="Model catalogue"
        subtitle="Models each router tier serves now. A switch is a request to the cluster administrator; nothing on the cluster changes from this page."
      />
      <QueryStatus query={catalogue} loading="Loading the model catalogue" failure="The model catalogue could not be loaded">
        {(tiers) => (
          <>
            <div className="grid gap-4 lg:grid-cols-2">
              {tiers.map((tier) => (
                <TierPanel
                  key={tier.tier}
                  tier={tier}
                  onRetry={() => {
                    void catalogue.refetch();
                  }}
                />
              ))}
            </div>
            <Panel title="Request a model switch">
              <SwitchRequestForm tiers={tiers} />
            </Panel>
          </>
        )}
      </QueryStatus>
      <QueryStatus query={switches} loading="Loading the switch requests" failure="The switch requests could not be loaded">
        {(list) => (
          <>
            {list
              .filter((request) => request.state === 'requested')
              .map((request) => (
                <WaitingSwitch key={request.id} request={request} />
              ))}
            <Panel title="Switch requests" flush={list.length > 0}>
              {list.length === 0 ? (
                <EmptyState
                  title="No switch has been requested"
                  detail="Requests appear here with who made them and what the cluster administrator did."
                />
              ) : (
                <SwitchHistory switches={list} />
              )}
            </Panel>
          </>
        )}
      </QueryStatus>
    </>
  );
}
