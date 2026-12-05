import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { useSearchParams } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { PageHead } from '../../ui/PageHead';
import { EmptyState } from '../../ui/states';
import { chatModelsQuery } from './api';
import { Conversation } from './Conversation';
import { answeredBy } from './modelName';
import { useAudience } from '../../shell/audience';

export default function ChatPage() {
  const models = useQuery(chatModelsQuery);
  const audience = useAudience();
  const student = audience === 'student';
  const [search] = useSearchParams();
  const [chosen, setChosen] = useState<string | undefined>(undefined);
  const list = models.data ?? [];
  const asked = search.get('model');
  const model =
    [chosen, asked].find((id) => id !== null && id !== undefined && list.some((entry) => entry.id === id)) ??
    list[0]?.id;
  const who = model === undefined ? (student ? 'the class model' : 'the model') : answeredBy(model, student);
  return (
    <>
      <PageHead
        title="Chat"
        subtitle={`Ask ${who} anything ${student ? 'about your course' : 'about your teaching or research'}. It can be wrong, so check important answers.`}
      />
      <QueryStatus query={models} loading="Loading the models" failure="The model list could not be loaded">
        {(loaded) =>
          loaded.length === 0 || model === undefined ? (
            <EmptyState
              title="The class model is not available right now"
              detail="Try again later, or tell the AI Lab administrators."
            />
          ) : (
            <Conversation models={loaded} model={model} onModel={setChosen} student={student} />
          )
        }
      </QueryStatus>
    </>
  );
}
