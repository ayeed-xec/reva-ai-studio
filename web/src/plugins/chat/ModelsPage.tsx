import { useQuery } from '@tanstack/react-query';
import { Link } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { PageHead } from '../../ui/PageHead';
import { UpdatedAgo } from '../../ui/UpdatedAgo';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { classModelsQuery } from './api';
import { modelName, tierName } from './modelName';
import { useAudience } from '../../shell/audience';

export default function ModelsPage() {
  const models = useQuery(classModelsQuery);
  const audience = useAudience();
  return (
    <>
      <PageHead
        title="Available models"
        actions={<UpdatedAgo at={models.dataUpdatedAt} />}
        subtitle={
          audience === 'student'
            ? 'The models you can chat with in your classes, and the ones that make embeddings.'
            : 'The models you can chat with, and the ones that make embeddings. Student models are open to every class; researcher models are listed only for people who may use them.'
        }
      />
      <QueryStatus query={models} loading="Loading the models" failure="The model list could not be loaded">
        {({ models: chat, embedding_models: embedding, tiers }) => {
          const list = [
            ...chat.map((model) => ({ ...model, use: 'Chat' })),
            ...embedding.map((model) => ({ ...model, use: 'Embeddings' })),
          ];
          const stopped = tiers.filter((entry) => !entry.running);
          const down =
            stopped.length === 0 ? null : (
              <p role="status" className="text-sm text-warn">
                {stopped.map((entry) => `${tierName[entry.tier]} tier: not running, so its models are not listed.`).join(' ')}
              </p>
            );
          return list.length === 0 ? (
            <>
              {down}
              <EmptyState
                title="The class model is not available right now"
                detail="Try again later, or tell the AI Lab administrators."
              />
            </>
          ) : (
            <>
              {down}
              <Table
              caption={audience === 'student' ? 'Models for classes' : 'Models you can use'}
              rows={list}
              rowKey={(model) => model.id}
              columns={[
                {
                  header: 'Name',
                  cell: (model) =>
                    model.use === 'Chat' ? (
                      <Link className="text-sm font-medium text-action" to={`/chat?model=${encodeURIComponent(model.id)}`}>
                        {modelName(model.id)}
                      </Link>
                    ) : (
                      modelName(model.id)
                    ),
                },
                { header: 'Model id', cell: (model) => <span className="font-mono">{model.id}</span> },
                { header: 'Used for', cell: (model) => model.use },
                { header: 'Tier', cell: (model) => tierName[model.tier] },
              ]}
              />
            </>
          );
        }}
      </QueryStatus>
    </>
  );
}
