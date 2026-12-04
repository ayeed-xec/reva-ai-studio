import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { PageHead } from '../../ui/PageHead';
import { EmptyState } from '../../ui/states';
import { chatModels, playgroundModelsQuery } from './api';
import { Playground } from './Playground';

export default function PlaygroundPage() {
  const models = useQuery(playgroundModelsQuery);
  return (
    <>
      <PageHead
        title="Practice with lab limits"
        subtitle="Try the class model with the same length limits your labs use. You do not need an access key; the studio signs you in. Live classes and graded work are answered first."
      />
      <QueryStatus query={models} loading="Loading the models" failure="The model list could not be loaded">
        {(served) => {
          const list = chatModels(served);
          return list.length === 0 ? (
            <EmptyState
              title="The class model is not available right now"
              detail="Try again later, or tell the AI Lab administrators."
            />
          ) : (
            <Playground models={list.map((model) => model.id)} />
          );
        }}
      </QueryStatus>
    </>
  );
}
