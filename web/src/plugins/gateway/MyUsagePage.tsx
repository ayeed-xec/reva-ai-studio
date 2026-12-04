import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { BudgetList, SliceTable, TokensChart, TotalsRow } from './UsageViews';
import { dayOffset, myUsageQuery } from './usageApi';

export default function MyUsagePage() {
  const usage = useQuery(myUsageQuery);
  const today = dayOffset(0);
  const monthStart = `${today.slice(0, 8)}01`;
  return (
    <>
      <PageHead
        title="My usage"
        subtitle="The AI tokens you have used across chat, the playground, lab notebooks and access keys. Days and months run on India time."
      />
      <QueryStatus query={usage} loading="Loading your usage" failure="Your usage could not be loaded">
        {(mine) => (
          <div className="flex flex-col gap-4">
            <Panel title="Your budget">
              <BudgetList budgets={mine.budgets} enforced={mine.enforced} />
            </Panel>
            <TotalsRow label="Today" totals={mine.today} />
            <TotalsRow label="This month" totals={mine.this_month} />
            <Panel title="Tokens this month">
              <TokensChart label="Your tokens each day this month" series={mine.days} from={monthStart} to={today} />
            </Panel>
            <div className="grid gap-4 lg:grid-cols-2">
              <Panel title="By model" flush>
                <SliceTable caption="Your tokens this month by model" heading="Model" rows={mine.by_model} />
              </Panel>
              <Panel title="By where you asked" flush>
                <SliceTable caption="Your tokens this month by source" heading="Source" rows={mine.by_source} />
              </Panel>
            </div>
          </div>
        )}
      </QueryStatus>
    </>
  );
}
