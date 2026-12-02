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
      <PageHead title="Chat" subtitle="Ask the class model anything about your course. It can be wrong, so check important answers." />
      <QueryStatus query={models} loading="Loading the models" failure="The model list could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <EmptyState
              title="The class model is not available right now"
              detail="Try again later, or tell the AI Lab administrators."
            />
          ) : (
            <Conversation models={list.map((model) => model.id)} />
          )
        }
      </QueryStatus>
    </>
  );
}
