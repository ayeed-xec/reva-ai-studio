import { queryOptions, useQuery } from '@tanstack/react-query';
import { answerOf, studioApi } from '../../api/client';
import type { components } from '../../api/schema';
import { useIsAdmin } from '../../shell/audience';
import { QueryStatus } from '../../shell/QueryStatus';
import { Panel } from '../../ui/Panel';
import { PageHead } from '../../ui/PageHead';
import { Pill, type PillTone } from '../../ui/Pill';
import { EmptyState } from '../../ui/states';

type Release = components['schemas']['Release'];
type ReleaseState = Release['state'];

const states: Record<ReleaseState, { label: string; tone: PillTone }> = {
  released: { label: 'Released', tone: 'ok' },
  in_progress: { label: 'In progress', tone: 'info' },
  planned: { label: 'Planned', tone: 'neutral' },
};

const releasesQuery = queryOptions({
  queryKey: ['releases', 'status'],
  queryFn: async () => (await answerOf(studioApi.GET('/api/releases/status'))).releases,
  staleTime: 5 * 60 * 1000,
});

function latest(list: readonly Release[]) {
  return list.filter((release) => release.state === 'released').slice(-2).reverse();
}

function WhatsNew() {
  const releases = useQuery(releasesQuery);
  return (
    <>
      <PageHead title="What's new" subtitle="What the latest two releases added." />
      <QueryStatus query={releases} loading="Loading what's new" failure="What's new could not be loaded">
        {(list) => {
          const shown = latest(list);
          return shown.length === 0 ? (
            <EmptyState title="Nothing new yet" detail="New things you can do appear here after each release." />
          ) : (
            <div className="flex flex-col gap-6">
              {shown.map((release) => (
                <Panel key={release.id} title={release.theme}>
                  <ul aria-label={`New in ${release.theme}`} className="list-disc space-y-2 pl-5 text-base">
                    {(release.features ?? []).map((feature) => (
                      <li key={feature}>{feature}</li>
                    ))}
                  </ul>
                </Panel>
              ))}
            </div>
          );
        }}
      </QueryStatus>
    </>
  );
}

export default function ReleasesPage() {
  return useIsAdmin() ? <ReleasePlan /> : <WhatsNew />;
}

function PlannedRelease({ release }: { release: Release }) {
  const features = release.features ?? [];
  const { label, tone } = states[release.state];
  return (
    <li aria-label={release.id} className="grid gap-x-8 gap-y-3 px-6 py-6 sm:grid-cols-[6rem_minmax(0,1fr)_auto]">
      <p className="flex items-baseline gap-2 sm:flex-col sm:gap-0.5">
        <span className="text-base font-medium text-ink">{release.id}</span>
        <span className="font-mono text-xs text-muted">{release.tag}</span>
      </p>
      <div className="flex min-w-0 flex-col gap-3">
        <h2 className="text-md font-medium tracking-tight text-ink">{release.theme}</h2>
        {features.length === 0 ? null : (
          <ul aria-label={`Features in ${release.id}`} className="list-disc space-y-1.5 pl-4 text-sm text-text">
            {features.map((feature) => (
              <li key={feature}>{feature}</li>
            ))}
          </ul>
        )}
        <details className="text-sm text-muted">
          <summary className="cursor-pointer font-medium hover:text-ink">Demo and work packages</summary>
          <p className="mt-2">{release.demo}</p>
          <p className="mt-1">{release.work_packages}</p>
        </details>
      </div>
      <div>
        <Pill tone={tone}>{label}</Pill>
      </div>
    </li>
  );
}

function ReleasePlan() {
  const releases = useQuery(releasesQuery);
  return (
    <>
      <PageHead
        title="What's new"
        subtitle="What each release adds, and what is planned next."
      />
      <QueryStatus query={releases} loading="Loading the release plan" failure="The release plan could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <EmptyState title="No releases are planned" detail="The release plan is empty." />
          ) : (
            <ol aria-label="Release plan" className="divide-y divide-line/70 overflow-hidden rounded-lg bg-bg shadow-cell">
              {list.map((release) => (
                <PlannedRelease key={release.id} release={release} />
              ))}
            </ol>
          )
        }
      </QueryStatus>
    </>
  );
}
