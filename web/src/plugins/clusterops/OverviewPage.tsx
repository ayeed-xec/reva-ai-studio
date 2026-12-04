import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { areaPages, areasQuery, readinessQuery, verdictWords, type ClusterReadiness } from './api';
import { ConsoleLinks } from './ConsoleLinks';

export default function OverviewPage() {
  const areas = useQuery(areasQuery);
  return (
    <>
      <PageHead
        title="Cluster console"
        subtitle="Check the GPU servers, see what is wrong and fix it, without signing in to Rancher."
      />
      <ConsoleLinks />
      <QueryStatus query={areas} loading="Loading the cluster console" failure="The cluster console could not be loaded">
        {(overview) => {
          const ready = overview.areas.filter((area) => area.ready);
          const later = overview.areas.filter((area) => !area.ready);
          return (
            <>
              {overview.dry_run_only ? (
                <p role="note" className="rounded-box border border-line bg-info-bg px-4 py-3 text-sm text-info">
                  Practice mode is on: every change is checked and recorded, but nothing is sent to the cluster.
                </p>
              ) : null}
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
      ? 'Nothing blocks turning practice mode off. Set dry_run_only = false under [clusterops] and restart the studio when MiPhi agree.'
      : 'Practice mode is off and nothing blocks changes.'
    : 'Fix what blocks below before practice mode is turned off; until then model downloads, copies and folder checks fail on the cluster.';
  return (
    <div className="flex flex-col gap-3 text-sm text-text">
      <p>{summary}</p>
      <ul aria-label="Readiness checks" className="flex flex-col gap-2">
        {readiness.findings.map((finding) => (
          <li key={finding.id} className="flex flex-col gap-1">
            <span className="flex flex-wrap items-center gap-2 font-semibold text-ink">
              <Pill tone={verdictWords[finding.verdict].tone}>{verdictWords[finding.verdict].label}</Pill>
              {finding.label}
            </span>
            <span className="text-muted">{finding.detail}</span>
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
