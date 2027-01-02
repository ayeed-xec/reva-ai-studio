import { useQuery } from '@tanstack/react-query';
import { Link } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { Icon } from '../../ui/Icon';
import { PageHead } from '../../ui/PageHead';
import { Pill } from '../../ui/Pill';
import { UpdatedAgo } from '../../ui/UpdatedAgo';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { classModelsQuery, type ChatModel } from './api';
import { modelName, tierName } from './modelName';
import { useAudience } from '../../shell/audience';

interface Listed extends ChatModel {
  use: string;
}

function ModelCards({ list }: { list: readonly Listed[] }) {
  return (
    <ul aria-label="Models for classes" className="grid gap-5 sm:grid-cols-2 xl:grid-cols-3">
      {list.map((model) => {
        const talks = model.use === 'Chat';
        return (
          <li key={model.id} className="flex flex-col gap-8 rounded-panel bg-bg p-7 shadow-cell">
            <div className="flex items-start justify-between gap-4">
              <span className="flex size-12 items-center justify-center rounded-pill bg-side text-ink">
                <Icon name={talks ? 'chat' : 'dataset'} size={22} />
              </span>
              <Pill>{model.use}</Pill>
            </div>
            <div className="flex flex-1 flex-col gap-1.5">
              <h2 className="text-xl font-medium tracking-tight text-ink">{modelName(model.id)}</h2>
              <p className="text-base text-muted">
                {talks
                  ? 'Answers questions and explains your code.'
                  : 'Turns text into numbers, so your code can compare meanings.'}
              </p>
              <p className="mt-1 font-mono text-xs break-all text-muted">{model.id}</p>
            </div>
            {talks ? (
              <div>
                <ButtonLink
                  variant="primary"
                  to={`/chat?model=${encodeURIComponent(model.id)}`}
                  aria-label={`Chat with ${modelName(model.id)}`}
                >
                  Chat
                </ButtonLink>
              </div>
            ) : null}
          </li>
        );
      })}
    </ul>
  );
}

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
              {audience === 'student' ? <ModelCards list={list} /> : <Table
              caption="Models you can use"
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
              />}
            </>
          );
        }}
      </QueryStatus>
    </>
  );
}
