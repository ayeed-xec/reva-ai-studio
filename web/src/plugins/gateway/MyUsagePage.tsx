import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { Kpi, KpiRow } from '../../ui/Kpi';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { BudgetList, SliceTable, TokensPanel, UsageOverview, inAndOut } from './UsageViews';
import { dayOffset, myUsageQuery, tokens, type UsageTotals } from './usageApi';

function requestsDetail(today: UsageTotals, month: UsageTotals) {
  const refused = month.refused === 0 ? '' : `, ${tokens(month.refused)} refused this month`;
  return `${tokens(today.requests)} today${refused}`;
}

function MyNumbers({ today, month }: { today: UsageTotals; month: UsageTotals }) {
  return (
    <KpiRow>
      <Kpi label="Tokens today" value={tokens(today.input_tokens + today.output_tokens)} detail={inAndOut(today)} />
      <Kpi label="Tokens this month" value={tokens(month.input_tokens + month.output_tokens)} detail={inAndOut(month)} />
      <Kpi
        label="Requests this month"
        value={tokens(month.requests)}
        detail={requestsDetail(today, month)}
      />
    </KpiRow>
  );
}

export default function MyUsagePage() {
  const usage = useQuery(myUsageQuery);
  const today = dayOffset(0);
  const monthStart = `${today.slice(0, 8)}01`;
  return (
    <>
      <PageHead
        title="My usage"
        subtitle="The AI tokens you have used in chat, labs and your own code. Days and months run on India time."
      />
      <QueryStatus query={usage} loading="Loading your usage" failure="Your usage could not be loaded">
        {(mine) => (
          <>
            {mine.budgets.length === 0 ? (
              <BudgetList budgets={mine.budgets} enforced={mine.enforced} />
            ) : (
              <Panel title="Your budget">
                <BudgetList budgets={mine.budgets} enforced={mine.enforced} />
              </Panel>
            )}
            <UsageOverview
              empty={mine.days.length === 0}
              numbers={<MyNumbers today={mine.today} month={mine.this_month} />}
              chart={
                <TokensPanel
                  title="Tokens this month"
                  label="Your tokens each day this month"
                  series={mine.days}
                  from={monthStart}
                  to={today}
                />
              }
            />
            {mine.by_model.length === 0 && mine.by_source.length === 0 ? null : (
              <div className="grid items-start gap-4 lg:grid-cols-2">
                <Panel title="By where you asked" flush>
                  <SliceTable caption="Your tokens this month by source" heading="Source" rows={mine.by_source} />
                </Panel>
                <Panel title="By model" flush>
                  <SliceTable caption="Your tokens this month by model" heading="Model" rows={mine.by_model} />
                </Panel>
              </div>
            )}
          </>
        )}
      </QueryStatus>
    </>
  );
}
