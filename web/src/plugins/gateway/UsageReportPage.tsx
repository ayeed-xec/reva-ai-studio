import { keepPreviousData, useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { Link } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { EmptyState } from '../../ui/states';
import { SliceTable, TokensChart, TotalsRow } from './UsageViews';
import { ExportUsage, UsageFiltersBar, filtersOf, startingFilters } from './UsageFiltersBar';
import { KeyUsagePanels } from './KeyUsagePanels';
import { roleLabels, usageReportQuery } from './usageApi';

interface UsageReportPageProps {
  everyone: boolean;
}

export function UsageReportPage({ everyone }: UsageReportPageProps) {
  const [state, setState] = useState(startingFilters);
  const filters = filtersOf(state);
  const report = useQuery({ ...usageReportQuery(filters), placeholderData: keepPreviousData });
  const base = everyone ? '/admin/usage' : '/teaching/usage';
  return (
    <>
      <PageHead
        title={everyone ? 'Token usage' : 'Batch usage'}
        subtitle={
          everyone
            ? 'Who used how many AI tokens, through which model and from where. Questions asked on the Chat page are counted under the source Chat and included in every total. Days run on India time.'
            : 'AI tokens used by the students in the batches you teach, including their questions on the Chat page. Days run on India time.'
        }
        actions={<ExportUsage filters={filters} />}
      />
      <div className="flex flex-col gap-4">
        <UsageFiltersBar state={state} onChange={setState} everyone={everyone} />
        <QueryStatus query={report} loading="Loading token usage" failure="Token usage could not be loaded">
          {(usage) =>
            usage.scope === 'no_batches' ? (
              <EmptyState
                title="You do not teach a batch yet"
                detail="Batch usage shows your students' AI use once you teach a batch. Ask the AI Lab administrators to add you to one."
              />
            ) : (
              <div className="flex flex-col gap-4">
                <TotalsRow label="In this range" totals={usage.totals} />
                <Panel title="Tokens over time">
                  <TokensChart
                    label={`Input and output tokens by ${usage.bucket}`}
                    series={usage.series}
                    from={usage.from}
                    to={usage.to}
                  />
                </Panel>
                <Panel title="Top users" flush>
                  <SliceTable
                    caption="People who used the most tokens"
                    heading="Person"
                    rows={usage.top_people}
                    name={(person) => (
                      <Link to={`${base}/people/${person.key}`} className="text-action">
                        {person.label}
                      </Link>
                    )}
                  />
                </Panel>
                <div className="grid gap-4 lg:grid-cols-2">
                  <Panel title="By model" flush>
                    <SliceTable caption="Tokens by model" heading="Model" rows={usage.by_model} />
                  </Panel>
                  <Panel title="By source" flush>
                    <SliceTable caption="Tokens by source" heading="Source" rows={usage.by_source} />
                  </Panel>
                  {everyone ? (
                    <Panel title="By role" flush>
                      <SliceTable
                        caption="Tokens by role"
                        heading="Role"
                        rows={usage.by_role}
                        name={(role) => roleLabels[role.key] ?? role.label}
                      />
                    </Panel>
                  ) : null}
                  <Panel title="By batch" flush>
                    <SliceTable caption="Tokens by batch" heading="Batch" rows={usage.by_batch} />
                  </Panel>
                  <Panel title="By lab" flush>
                    <SliceTable caption="Tokens by lab" heading="Lab" rows={usage.by_lab} />
                  </Panel>
                </div>
                {everyone ? <KeyUsagePanels from={filters.from} to={filters.to} /> : null}
              </div>
            )
          }
        </QueryStatus>
      </div>
    </>
  );
}

export function AdminUsagePage() {
  return <UsageReportPage everyone />;
}

export function BatchUsagePage() {
  return <UsageReportPage everyone={false} />;
}
