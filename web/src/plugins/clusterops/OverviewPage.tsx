import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { areaPages, areasQuery, readinessQuery, verdictWords, type ClusterReadiness } from './api';
import { ConsoleLinks } from './ConsoleLinks';
import { ImageText, shortImage } from './ImageText';

export default function OverviewPage() {
  const areas = useQuery(areasQuery);
  return (
    <>
      <PageHead
        title="Cluster console (advanced)"
        subtitle="Check the GPU servers, see what is wrong and fix it, without signing in to Rancher."
      />
      <ConsoleLinks />
      <QueryStatus query={areas} loading="Loading the cluster console" failure="The cluster console could not be loaded">
        {(overview) => {
          const inStudio = (area: (typeof overview.areas)[number]) => area.ready || area.id === 'access';
          const ready = overview.areas.filter(inStudio);
          const later = overview.areas.filter((area) => !inStudio(area));
          return (
            <>
              <div className="grid gap-4 md:grid-cols-2">
                {ready.map((area) => (
                  <Panel
                    key={area.id}
                    title={area.title}
                    actions={
                      <ButtonLink variant="primary" to={areaPages[area.id] ?? '/clusterops'}>
                        Open {area.title.toLowerCase()}
                      </ButtonLink>
                    }
                  >
                    <p className="text-sm text-text">{area.purpose}</p>
                  </Panel>
                ))}
              </div>
              <Readiness />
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
    <div className="flex flex-col gap-3 text-sm text-text">
      <p>{summary}</p>
      <p className="text-muted">
        Helper image:{' '}
        <span title={readiness.helper_image} className="font-mono">
          {shortImage(readiness.helper_image)}
        </span>
      </p>
      <ul aria-label="Readiness checks" className="flex flex-col gap-2">
        {readiness.findings.map((finding) => (
          <li key={finding.id} className="flex flex-col gap-1">
            <span className="flex flex-wrap items-center gap-2 font-semibold text-ink">
              <Pill tone={verdictWords[finding.verdict].tone}>{verdictWords[finding.verdict].label}</Pill>
              {finding.label}
            </span>
            <span className="text-muted">
              <ImageText text={finding.detail} />
            </span>
          </li>
        ))}
      </ul>
    </div>
  );
}

function Readiness() {
  const readiness = useQuery(readinessQuery);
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
