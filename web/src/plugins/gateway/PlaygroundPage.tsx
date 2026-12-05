import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { PageHead } from '../../ui/PageHead';
import { EmptyState } from '../../ui/states';
import { chatModels, modelTiersQuery, playgroundModelsQuery, researcherFirst } from './api';
import { Playground } from './Playground';
import { useAudience, type Audience } from '../../shell/audience';

const subtitles: Record<Audience, string> = {
  student:
    'Try the class model with the same length limits your labs use. You do not need an access key; the studio signs you in. Live classes and graded work are answered first.',
  staff:
    'Try the models with the same length limits students get in labs, so you can see what your class will see. You do not need an access key; the studio signs you in.',
  researcher:
    'Try the models you can use, with the playground length limits. You do not need an access key; the studio signs you in. Live classes and graded work are answered first.',
};

export default function PlaygroundPage() {
  const models = useQuery(playgroundModelsQuery);
  const audience = useAudience();
  const tiers = useQuery({
    ...modelTiersQuery,
    enabled: audience === 'researcher',
  });
  const researcher = tiers.data?.models.filter((model) => model.tier === 'researcher').map((model) => model.id) ?? [];
  const waiting = audience === 'researcher' && tiers.isPending;
  return (
    <>
      <PageHead title="Playground" subtitle={subtitles[audience]} />
      <QueryStatus query={models} loading="Loading the models" failure="The model list could not be loaded">
        {(served) => {
          const list = researcherFirst(
            chatModels(served).map((model) => model.id),
            researcher,
          );
          if (waiting) {
            return <p className="text-sm text-muted">Loading the models</p>;
          }
          return list.length === 0 ? (
            <EmptyState
              title="The class model is not available right now"
              detail="Try again later, or tell the AI Lab administrators."
            />
          ) : (
            <Playground key={list[0]} models={list} />
          );
        }}
      </QueryStatus>
    </>
  );
}
