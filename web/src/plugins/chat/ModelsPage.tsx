import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { PageHead } from '../../ui/PageHead';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { chatModelsQuery } from './api';

export default function ModelsPage() {
  const models = useQuery(chatModelsQuery);
  return (
    <>
      <PageHead title="Models" subtitle="Chat models served on the student tier of the REVA GPU cluster." />
      <QueryStatus query={models} loading="Loading the models" failure="The model list could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <EmptyState
              title="No chat model is being served"
              detail="The student tier has no chat model running right now. Ask the AI Lab administrators to start one."
            />
          ) : (
            <Table
              caption="Chat models on the student tier"
              rows={list}
              rowKey={(model) => model.id}
              columns={[
                { header: 'Model', cell: (model) => <span className="font-mono">{model.id}</span> },
                { header: 'Tier', cell: () => 'Student' },
                { header: 'Used for', cell: () => 'Chat' },
              ]}
            />
          )
        }
      </QueryStatus>
    </>
  );
}
