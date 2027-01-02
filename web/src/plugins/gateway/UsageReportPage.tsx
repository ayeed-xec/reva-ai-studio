import { keepPreviousData, useQuery } from '@tanstack/react-query';
import { useId, useState } from 'react';
import { Link } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Tabs } from '../../ui/Tabs';
import { EmptyState } from '../../ui/states';
import { SliceTable, TokensPanel, Totals, UsageOverview } from './UsageViews';
import { BucketChoice, ExportUsage, UsageFiltersBar, filtersOf, startingFilters } from './UsageFiltersBar';
import { KeyUsagePanels } from './KeyUsagePanels';
import { roleLabels, usageReportQuery, type UsageFilters, type UsageReport } from './usageApi';

interface BreakdownProps {
  usage: UsageReport;
  filters: UsageFilters;
  everyone: boolean;
}

function Breakdown({ usage, filters, everyone }: BreakdownProps) {
  const titleId = useId();
  return (
    <section aria-labelledby={titleId} className="flex flex-col gap-4">
      <h2 id={titleId} className="text-md font-medium tracking-tight text-ink">
        Breakdown
      </h2>
      <Tabs
        label="Break the tokens down by"
        tabs={[
          {
            id: 'source',
            label: 'Source',
            panel: <SliceTable caption="Tokens by source" heading="Source" rows={usage.by_source} />,
          },
          {
            id: 'model',
            label: 'Model',
            panel: <SliceTable caption="Tokens by model" heading="Model" rows={usage.by_model} />,
          },
          ...(everyone
            ? [
                {
                  id: 'role',
                  label: 'Role',
                  panel: (
                    <SliceTable
                      caption="Tokens by role"
                      heading="Role"
                      rows={usage.by_role}
                      name={(role) => roleLabels[role.key] ?? role.label}
                    />
                  ),
                },
              ]
            : []),
          {
            id: 'batch',
            label: 'Batch',
            panel: <SliceTable caption="Tokens by batch" heading="Batch" rows={usage.by_batch} />,
          },
          { id: 'lab', label: 'Lab', panel: <SliceTable caption="Tokens by lab" heading="Lab" rows={usage.by_lab} /> },
          ...(everyone
            ? [{ id: 'keys', label: 'Access keys', panel: <KeyUsagePanels from={filters.from} to={filters.to} /> }]
            : []),
        ]}
      />
    </section>
  );
}

export function UsageReportPage({ everyone }: { everyone: boolean }) {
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
            ? 'AI tokens used across the studio, including the Chat page. Days run on India time.'
            : 'AI tokens used by students in the batches you teach, including the Chat page. Days run on India time.'
        }
        actions={<ExportUsage filters={filters} />}
      />
      <UsageFiltersBar state={state} onChange={setState} everyone={everyone} />
      <QueryStatus query={report} loading="Loading token usage" failure="Token usage could not be loaded">
        {(usage) =>
          usage.scope === 'no_batches' ? (
            <EmptyState
              title="You do not teach a batch yet"
              detail="Batch usage shows your students' AI use once you teach a batch. Ask the AI Lab administrators to add you to one."
            />
          ) : (
            <>
              <UsageOverview
                empty={usage.series.length === 0}
                numbers={<Totals totals={usage.totals} />}
                chart={
                  <TokensPanel
                    title="Tokens over time"
                    label={`Input and output tokens by ${usage.bucket}`}
                    series={usage.series}
                    from={usage.from}
                    to={usage.to}
                    bucket={usage.bucket}
                    actions={<BucketChoice state={state} onChange={setState} />}
                  />
                }
              />
              <Panel title="Top users" flush>
                <SliceTable
                  caption="People who used the most tokens"
                  heading="Person"
                  rows={usage.top_people}
                  name={(person) => (
                    <Link to={`${base}/people/${person.key}`} className="font-medium text-ink hover:text-action">
                      {person.label}
                    </Link>
                  )}
                />
              </Panel>
              <Breakdown usage={usage} filters={filters} everyone={everyone} />
            </>
          )
        }
      </QueryStatus>
    </>
  );
}

export function AdminUsagePage() {
  return <UsageReportPage everyone />;
}

export function BatchUsagePage() {
  return <UsageReportPage everyone={false} />;
}
