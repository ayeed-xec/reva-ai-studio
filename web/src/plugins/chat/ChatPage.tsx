import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { PageHead } from '../../ui/PageHead';
import { EmptyState } from '../../ui/states';
import { chatModelsQuery } from './api';
import { Conversation } from './Conversation';

export default function ChatPage() {
  const models = useQuery(chatModelsQuery);
  return (
    <>
      <PageHead title="Chat" subtitle="Ask the student model. Its answer appears word by word as it is written." />
      <QueryStatus query={models} loading="Loading the models" failure="The model list could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <EmptyState
              title="No chat model is being served"
              detail="The student tier has no chat model running right now. Ask the AI Lab administrators to start one."
            />
          ) : (
            <Conversation models={list.map((model) => model.id)} />
          )
        }
      </QueryStatus>
    </>
  );
}
