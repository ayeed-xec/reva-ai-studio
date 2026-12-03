import { queryOptions, useQuery } from '@tanstack/react-query';
import { answerOf, studioApi } from '../../api/client';
import type { components } from '../../api/schema';
import { QueryStatus } from '../../shell/QueryStatus';
import { PageHead } from '../../ui/PageHead';
import { Pill, type PillTone } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';

type ReleaseState = components['schemas']['Release']['state'];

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

export default function ReleasesPage() {
  const releases = useQuery(releasesQuery);
  return (
    <>
      <PageHead title="What's built" subtitle="The studio ships in releases. Each one ends with a demo you can try." />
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
