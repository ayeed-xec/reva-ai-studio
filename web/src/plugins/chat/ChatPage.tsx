import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { useSearchParams } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { PageHead } from '../../ui/PageHead';
import { EmptyState } from '../../ui/states';
import { chatModelsQuery } from './api';
import { Conversation } from './Conversation';
import { answeredBy, CLASS_MODEL, modelName } from './modelName';
import { useAudience } from '../../shell/audience';

function subtitleOf(model: string | undefined, student: boolean) {
  if (student) {
    const name = model === undefined ? CLASS_MODEL : modelName(model);
    return name === CLASS_MODEL
      ? 'Ask the class model anything about your course.'
      : `Ask the class model (${name}) anything about your course.`;
  }
  const who = model === undefined ? 'the model' : answeredBy(model, false);
  return `Ask ${who} anything about your teaching or research. It can be wrong, so check important answers.`;
}

export default function ChatPage() {
  const models = useQuery(chatModelsQuery);
  const audience = useAudience();
  const student = audience === 'student';
  const [search] = useSearchParams();
  const [chosen, setChosen] = useState<string | undefined>(undefined);
  const list = models.data ?? [];
  const asked = search.get('model');
  const preferred =
    audience === 'researcher' ? (list.find((entry) => entry.tier === 'researcher') ?? list[0]) : list[0];
  const model =
    [chosen, asked].find((id) => id !== null && id !== undefined && list.some((entry) => entry.id === id)) ??
    preferred?.id;
  return (
    <>
      <PageHead title="AI chat" subtitle={subtitleOf(model, student)} />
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
