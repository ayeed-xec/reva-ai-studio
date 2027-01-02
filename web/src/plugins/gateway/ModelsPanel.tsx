import { useMutation, useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { Panel } from '../../ui/Panel';
import { Table } from '../../ui/Table';
import { useToasts } from '../../ui/toasts';
import { NothingYet } from './CapsPanels';
import { modelTiersQuery, modelUses, servedModelsQuery, warmUp } from './api';

export function ModelsPanel() {
  const models = useQuery(servedModelsQuery);
  const tiers = useQuery(modelTiersQuery);
  const tierOf = (id: string) => {
    const tier = tiers.data?.models.find((model) => model.id === id)?.tier;
    if (tier === undefined) {
      return tiers.isPending ? 'Loading' : 'Not served to chat';
    }
    return tier === 'researcher' ? 'Researcher' : 'Student';
  };
  const show = useToasts((state) => state.show);
  const warming = useMutation({
    mutationFn: warmUp,
    onSuccess: () => {
      show('A warm-up request is queued for each chat model.', 'ok');
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });
  return (
    <Panel
      title="Models"
      flush
      actions={
        <Button
          size="sm"
          onClick={() => {
            warming.mutate();
          }}
          disabled={warming.isPending}
        >
          Warm up models
        </Button>
      }
    >
      <QueryStatus query={models} loading="Loading the models" failure="The model list could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <NothingYet
              title="No model is being served"
              detail="The class model is not running. Ask the cluster administrators to start one."
            />
          ) : (
            <Table
              caption="Models behind the gateway"
              rows={list}
              rowKey={(model) => model.id}
              columns={[
                { header: 'Model', cell: (model) => <span className="font-mono">{model.id}</span> },
                { header: 'Used for', cell: (model) => modelUses[model.kind] },
                { header: 'Tier', cell: (model) => (model.kind === 'embedding' ? '–' : tierOf(model.id)) },
              ]}
            />
          )
        }
      </QueryStatus>
    </Panel>
  );
}
