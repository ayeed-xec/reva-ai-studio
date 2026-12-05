import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { useRights } from '../../shell/useRights';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { EmptyState } from '../../ui/states';
import { useToasts } from '../../ui/toasts';
import { catalogueQuery, modelsOffQuery, SWITCH_MODELS, switchesQuery, switchModel } from './api';
import { SwitchHistory } from './SwitchHistory';
import { SwitchRequestForm } from './SwitchRequestForm';
import { TierPanel, type ModelAvailability } from './TierPanel';
import { WaitingSwitch } from './WaitingSwitch';

export default function ModelCataloguePage() {
  const catalogue = useQuery(catalogueQuery);
  const switches = useQuery(switchesQuery);
  const canSwitch = useRights().everywhere(SWITCH_MODELS);
  const off = useQuery({ ...modelsOffQuery, enabled: canSwitch });
  const queryClient = useQueryClient();
  const showToast = useToasts((state) => state.show);
  const switching = useMutation({
    mutationFn: ({ model, on }: { model: string; on: boolean }) => switchModel(model, on),
    onSuccess: async (result) => {
      showToast(
        result.on
          ? `${result.model} is on again for the playground, notebooks and access keys.`
          : `${result.model} is off for the playground, notebooks and access keys.`,
        'ok',
      );
      await queryClient.invalidateQueries({ queryKey: modelsOffQuery.queryKey });
    },
    onError: (error) => {
      showToast(error.message, 'err');
    },
  });
  const availability: ModelAvailability | undefined =
    off.data === undefined
      ? undefined
      : {
          off: new Set(off.data.map((entry) => entry.model)),
          busy: switching.isPending,
          onSwitch: (model, on) => {
            switching.mutate({ model, on });
          },
        };
  return (
    <>
      <PageHead
        title="Models people can use"
        subtitle="Models each router tier serves now. Turning a model off stops the gateway offering it, chat and embedding models alike; it stays loaded on the cluster. A switch is a request to the cluster administrator; nothing on the cluster changes from this page."
      />
      <QueryStatus query={catalogue} loading="Loading the model catalogue" failure="The model catalogue could not be loaded">
        {(tiers) => (
          <>
            <div className="grid gap-4 lg:grid-cols-2">
              {tiers.map((tier) => (
                <TierPanel
                  key={tier.tier}
                  tier={tier}
                  availability={availability}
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
