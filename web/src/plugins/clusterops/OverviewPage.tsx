import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { areaPages, areasQuery, readinessQuery } from './api';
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
              <Readiness />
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

function Readiness() {
  const readiness = useQuery(readinessQuery);
  return (
    <Panel
      title="Ready to change the cluster?"
      actions={
        <ButtonLink to="/clusterops/models">Open model files</ButtonLink>
      }
    >
      <QueryStatus query={readiness} loading="Checking the console" failure="The console could not check itself">
        {(found) => (
          <div className="flex flex-col gap-2 text-sm">
            <p className="text-muted">
              {found.ready
                ? 'Everything the console needs is in place. Practice mode can be turned off in studio.toml (RUNBOOK, cluster console).'
                : 'Fix each item marked Not ready before practice mode is turned off, or changes will fail on the cluster.'}
            </p>
            <ul className="flex flex-col gap-2">
              {found.checks.map((check) => (
                <li key={check.label} className="flex flex-wrap items-start gap-2">
                  {check.ok ? <Pill tone="ok">Ready</Pill> : <Pill tone="err">Not ready</Pill>}
                  <span className="font-medium text-ink">{check.label}</span>
                  <span className="text-muted">{check.detail}</span>
                </li>
              ))}
            </ul>
          </div>
        )}
      </QueryStatus>
    </Panel>
  );
}
