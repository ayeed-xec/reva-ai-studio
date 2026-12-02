import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { PageHead } from '../../ui/PageHead';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { chatModelsQuery } from './api';
import { modelName } from './modelName';

export default function ModelsPage() {
  const models = useQuery(chatModelsQuery);
  return (
    <>
      <PageHead title="Models" subtitle="The models your classes can chat with." />
      <QueryStatus query={models} loading="Loading the models" failure="The model list could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <EmptyState
              title="The class model is not available right now"
              detail="Try again later, or tell the AI Lab administrators."
            />
          ) : (
            <Table
              caption="Models for classes"
              rows={list}
              rowKey={(model) => model.id}
              columns={[
                { header: 'Name', cell: (model) => modelName(model.id) },
                { header: 'Model id', cell: (model) => <span className="font-mono">{model.id}</span> },
                { header: 'Used for', cell: () => 'Chat' },
              ]}
            />
          )
        }
      </QueryStatus>
    </>
  );
}
