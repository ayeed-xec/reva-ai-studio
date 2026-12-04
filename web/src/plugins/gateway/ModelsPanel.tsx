import { useMutation, useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { Panel } from '../../ui/Panel';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { useToasts } from '../../ui/toasts';
import { modelUses, servedModelsQuery, warmUp } from './api';

export function ModelsPanel() {
  const models = useQuery(servedModelsQuery);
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
      actions={
        <Button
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
            <EmptyState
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
                { header: 'Tier', cell: () => 'Student' },
              ]}
            />
          )
        }
      </QueryStatus>
    </Panel>
  );
}
