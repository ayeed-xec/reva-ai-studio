import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { PageHead } from '../../ui/PageHead';
import { EmptyState } from '../../ui/states';
import { playgroundModelsQuery } from './api';
import { Playground } from './Playground';

export default function PlaygroundPage() {
  const models = useQuery(playgroundModelsQuery);
  return (
    <>
      <PageHead
        title="Playground"
        subtitle="Try the student model with the same limits your labs use. Live classes and graded work are answered first."
      />
      <QueryStatus query={models} loading="Loading the models" failure="The model list could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <EmptyState
              title="No chat model is being served"
              detail="The student tier has no chat model running right now. Ask the AI Lab administrators to start one."
            />
          ) : (
            <Playground models={list.map((model) => model.id)} />
          )
        }
      </QueryStatus>
    </>
  );
}
