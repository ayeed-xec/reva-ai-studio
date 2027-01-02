import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState } from 'react';
import { QueryStatus } from '../../shell/QueryStatus';
import { useRights } from '../../shell/useRights';
import { Button } from '../../ui/Button';
import { Dialog } from '../../ui/Dialog';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { useToasts } from '../../ui/toasts';
import { catalogueQuery, modelsOffQuery, SWITCH_MODELS, switchesQuery, switchModel } from './api';
import { SwitchHistory } from './SwitchHistory';
import { SwitchRequestForm } from './SwitchRequestForm';
import { TierPanel, type ModelAvailability } from './TierPanel';
import { WaitingSwitch } from './WaitingSwitch';

export default function ModelCataloguePage() {
  const [requesting, setRequesting] = useState(false);
  const closeRequest = () => {
    setRequesting(false);
  };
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
  const waiting = (switches.data ?? []).filter((request) => request.state === 'requested');
  return (
    <>
      <PageHead
        title="Models people can use"
        subtitle="Turning a model off stops people using it. It stays loaded on the cluster."
        actions={
          catalogue.data === undefined ? undefined : (
            <Button
              variant={waiting.length === 0 ? 'primary' : 'secondary'}
              onClick={() => {
                setRequesting(true);
              }}
            >
              Request a model switch
            </Button>
          )
        }
      />
      {requesting && catalogue.data !== undefined ? (
        <Dialog
          wide
          title="Request a model switch"
          description="Nothing changes on the cluster until its administrator makes the switch."
          onClose={closeRequest}
        >
          <SwitchRequestForm tiers={catalogue.data} onDone={closeRequest} />
        </Dialog>
      ) : null}
      {waiting.map((request) => (
        <WaitingSwitch key={request.id} request={request} />
      ))}
      <QueryStatus query={catalogue} loading="Loading the model catalogue" failure="The model catalogue could not be loaded">
        {(tiers) => (
          <div className="flex flex-col gap-6">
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
        )}
      </QueryStatus>
      <QueryStatus query={switches} loading="Loading the switch requests" failure="The switch requests could not be loaded">
        {(list) => (
          <Panel title="Switch requests">
            {list.length === 0 ? (
              <p className="text-sm text-muted">No switch has been requested yet.</p>
            ) : (
              <SwitchHistory switches={list} />
            )}
          </Panel>
        )}
      </QueryStatus>
    </>
  );
}
