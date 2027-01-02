import { useQuery } from '@tanstack/react-query';
import { Link } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { areaPages, areasQuery, readinessQuery, verdictWords, type ClusterArea, type ClusterReadiness } from './api';
import { ConsoleLinks } from './ConsoleLinks';
import { HealthSummary } from './HealthSummary';
import { ImageText, shortImage } from './ImageText';

export default function OverviewPage() {
  const areas = useQuery(areasQuery);
  return (
    <>
      <PageHead title="Cluster console" subtitle="See what is wrong on the GPU servers and fix it, without Rancher." />
      <ConsoleLinks />
      <HealthSummary />
      <Readiness />
      <QueryStatus query={areas} loading="Loading the cluster console" failure="The cluster console could not be loaded">
        {(overview) => {
          const inStudio = (area: ClusterArea) => area.ready || area.id === 'access';
          const ready = overview.areas.filter(inStudio);
          const later = overview.areas.filter((area) => !inStudio(area));
          return (
            <>
              {ready.length === 0 ? null : (
                <nav aria-label="Console areas" className="flex flex-col gap-4">
                  <h2 className="text-md font-medium tracking-tight text-ink">What you can do here</h2>
                  <ul className="grid gap-3 sm:grid-cols-2 lg:grid-cols-3">
                    {ready.map((area) => (
                      <li key={area.id}>
                        <Link
                          to={areaPages[area.id] ?? '/clusterops'}
                          aria-label={`Open ${area.title.toLowerCase()}`}
                          className="flex h-full flex-col gap-1 rounded-lg bg-bg px-6 py-5 no-underline shadow-cell hover:bg-side"
                        >
                          <span className="text-base font-medium text-ink">{area.title}</span>
                          <span className="text-sm text-muted">{area.purpose}</span>
                        </Link>
                      </li>
                    ))}
                  </ul>
                </nav>
              )}
              {later.length === 0 ? null : (
                <p className="text-sm text-muted">
                  Still done in Rancher for now: {later.map((area) => area.title.toLowerCase()).join(', ')}.
                </p>
              )}
            </>
          );
        }}
      </QueryStatus>
    </>
  );
}

function ReadinessFindings({ readiness }: { readiness: ClusterReadiness }) {
  const summary = readiness.ready_to_leave_practice
    ? readiness.dry_run_only
      ? 'Nothing blocks turning practice mode off. When MiPhi agree, ask IT to turn it off in the server configuration file and restart the studio.'
      : 'Practice mode is off and nothing blocks changes.'
    : readiness.dry_run_only
      ? 'Fix what blocks below before practice mode is turned off; with it off as things stand, model downloads, copies, folder checks or serving changes would fail on the cluster.'
      : 'Practice mode is off but something below blocks: model downloads, copies, folder checks or serving changes fail on the cluster until it is fixed.';
  return (
    <div className="flex flex-col gap-4 text-sm text-text">
      <p className="max-w-[80ch]">{summary}</p>
      <ul aria-label="Readiness checks" className="flex flex-col gap-4">
        {readiness.findings.map((finding) => (
          <li key={finding.id} className="grid gap-x-4 gap-y-1 sm:grid-cols-[7.5rem_minmax(0,1fr)]">
            <span>
              <Pill tone={verdictWords[finding.verdict].tone}>{verdictWords[finding.verdict].label}</Pill>
            </span>
            <span className="flex min-w-0 flex-col gap-0.5">
              <span className="font-medium text-ink">{finding.label}</span>
              <span className="break-words text-muted">
                <ImageText text={finding.detail} />
              </span>
            </span>
          </li>
        ))}
      </ul>
      <p className="text-xs text-muted">
        Helper image:{' '}
        <span title={readiness.helper_image} className="font-mono">
          {shortImage(readiness.helper_image)}
        </span>
      </p>
    </div>
  );
}

function Readiness() {
  const readiness = useQuery(readinessQuery);
  if (readiness.isError) {
    return (
      <Panel
        title="Ready to leave practice mode?"
        actions={
          <Button
            busy={readiness.isFetching}
            onClick={() => {
              void readiness.refetch();
            }}
          >
            Check again
          </Button>
        }
      >
        <p role="alert" className="text-sm text-muted">
          The readiness check could not run. {readiness.error.message}
        </p>
      </Panel>
    );
  }
  return (
    <Panel title="Ready to leave practice mode?">
      <QueryStatus
        query={readiness}
        loading="Checking the helper image, permissions and folders"
        failure="The readiness check could not run"
      >
        {(found) => <ReadinessFindings readiness={found} />}
      </QueryStatus>
    </Panel>
  );
}
