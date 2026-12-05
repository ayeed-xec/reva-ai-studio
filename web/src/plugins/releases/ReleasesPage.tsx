import { queryOptions, useQuery } from '@tanstack/react-query';
import { answerOf, studioApi } from '../../api/client';
import type { components } from '../../api/schema';
import { useIsAdmin } from '../../shell/audience';
import { QueryStatus } from '../../shell/QueryStatus';
import { Panel } from '../../ui/Panel';
import { PageHead } from '../../ui/PageHead';
import { Pill, type PillTone } from '../../ui/Pill';
import { Table } from '../../ui/Table';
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
      <PageHead title="What's new" subtitle="What you can do in REVA AI Studio since the latest two releases." />
      <QueryStatus query={releases} loading="Loading what's new" failure="What's new could not be loaded">
        {(list) => {
          const shown = latest(list);
          return shown.length === 0 ? (
            <EmptyState title="Nothing new yet" detail="New things you can do appear here after each release." />
          ) : (
            <div className="flex flex-col gap-4">
              {shown.map((release) => (
                <Panel key={release.id} title={release.theme}>
                  <ul aria-label={`New in ${release.theme}`} className="list-disc space-y-1 pl-5 text-sm">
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

function ReleasePlan() {
  const releases = useQuery(releasesQuery);
  return (
    <>
      <PageHead
        title="What's new"
        subtitle="The full release plan: what each release adds, what is in progress and what is planned. Each release ends with a demo you can try."
      />
      <QueryStatus query={releases} loading="Loading the release plan" failure="The release plan could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <EmptyState title="No releases are planned" detail="The release plan is empty." />
          ) : (
            <Table
              caption="Release plan"
              rows={list}
              rowKey={(release) => release.id}
              columns={[
                {
                  header: 'Release',
                  cell: (release) => (
                    <span className="whitespace-nowrap font-semibold">
                      {release.id} <span className="font-mono text-xs text-muted">{release.tag}</span>
                    </span>
                  ),
                },
                { header: 'Theme', cell: (release) => release.theme },
                {
                  header: 'Status',
                  cell: (release) => <Pill tone={states[release.state].tone}>{states[release.state].label}</Pill>,
                },
                {
                  header: 'What you can do',
                  cell: (release) =>
                    release.features && release.features.length > 0 ? (
                      <ul aria-label={`Features in ${release.id}`} className="list-disc space-y-1 pl-4">
                        {release.features.map((feature) => (
                          <li key={feature}>{feature}</li>
                        ))}
                      </ul>
                    ) : null,
                },
                { header: 'Work packages', cell: (release) => release.work_packages },
                { header: 'Demo', cell: (release) => release.demo },
              ]}
            />
          )
        }
      </QueryStatus>
    </>
  );
}
