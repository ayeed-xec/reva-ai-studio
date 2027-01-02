import { keepPreviousData, useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { useParams } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button, ButtonLink } from '../../ui/Button';
import { Field, Select, TextInput } from '../../ui/Field';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Table } from '../../ui/Table';
import { useToasts } from '../../ui/toasts';
import {
  BudgetList,
  QuietLine,
  SliceTable,
  TokensPanel,
  Totals,
  TwoLines,
  UsageOverview,
  inAndOut,
} from './UsageViews';
import { BucketChoice, UsageFiltersBar, filtersOf, startingFilters, type FilterState } from './UsageFiltersBar';
import {
  lift,
  periodLabels,
  personUsageQuery,
  sourceLabels,
  tokens,
  topUp,
  type BudgetPeriod,
  type BudgetStatus,
  type UsageRequest,
} from './usageApi';
import { formatDateTime } from '../../ui/formatDate';

const outcomes: Record<string, string> = {
  completed: 'Answered',
  cut_short: 'Cut short',
  cancelled: 'Stopped',
  refused: 'Refused',
  failed: 'Failed',
};

function BudgetActions({ user, budgets }: { user: string; budgets: readonly BudgetStatus[] }) {
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const [period, setPeriod] = useState<BudgetPeriod>(budgets[0]?.period ?? 'day');
  const [extra, setExtra] = useState(10_000);
  const [reason, setReason] = useState('');
  const current = budgets.find((budget) => budget.period === period);
  const refresh = (message: string) => {
    void queryClient.invalidateQueries({ queryKey: ['gateway', 'usage', 'person', user] });
    setReason('');
    show(message, 'ok');
  };
  const adding = useMutation({
    mutationFn: () => topUp(user, period, extra, reason.trim()),
    onSuccess: () => {
      refresh(`Added ${tokens(extra)} tokens to this ${period === 'day' ? 'day' : 'month'}.`);
    },
  });
  const lifting = useMutation({
    mutationFn: (lifted: boolean) => lift(user, period, lifted, reason.trim()),
    onSuccess: (_, lifted) => {
      refresh(lifted ? 'The cap is lifted until it resets.' : 'The cap applies again.');
    },
  });
  const failure = adding.error ?? lifting.error;
  const busy = adding.isPending || lifting.isPending;

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    adding.mutate();
  }

  return (
    <form aria-label="Change this person's budget" onSubmit={submit} className="flex flex-col gap-5">
      <div className="grid gap-x-4 gap-y-5 sm:grid-cols-2">
        <Field label="Budget">
          {(control) => (
            <Select
              {...control}
              value={period}
              options={(['day', 'month'] as const).map((value) => ({ value, label: periodLabels[value] }))}
              onChange={(event) => {
                setPeriod(event.target.value as BudgetPeriod);
              }}
            />
          )}
        </Field>
        <Field label="Extra tokens">
          {(control) => (
            <TextInput
              {...control}
              type="number"
              min={1}
              inputMode="numeric"
              value={Number.isNaN(extra) ? '' : String(extra)}
              onChange={(event) => {
                setExtra(event.target.valueAsNumber);
              }}
            />
          )}
        </Field>
        <div className="sm:col-span-2">
        <Field label="Reason" hint="For example: project demo, viva, exam re-sit">
          {(control) => (
            <TextInput
              {...control}
              value={reason}
              onChange={(event) => {
                setReason(event.target.value);
              }}
            />
          )}
        </Field>
        </div>
      </div>
      <p className="text-sm text-muted">
        A top-up or a lifted cap lasts until the budget resets at midnight IST. Both are written to the change history.
      </p>
      {failure === null ? null : (
        <p role="alert" className="text-sm font-medium text-err">
          {failure.message}
        </p>
      )}
      <div className="flex flex-wrap justify-end gap-2">
        <Button
          disabled={busy || reason.trim() === ''}
          onClick={() => {
            lifting.mutate(current?.lifted !== true);
          }}
        >
          {current?.lifted === true ? 'Put the cap back' : 'Lift the cap'}
        </Button>
        <Button type="submit" variant="primary" disabled={busy || reason.trim() === '' || !(extra > 0)}>
          Add tokens
        </Button>
      </div>
    </form>
  );
}

const requestColumns = [
  {
    header: 'Request',
    cell: (request: UsageRequest) => <TwoLines main={sourceLabels[request.source]} more={request.model} />,
  },
  {
    header: 'Result',
    cell: (request: UsageRequest) => (
      <TwoLines main={outcomes[request.outcome] ?? request.outcome} more={formatDateTime(request.at)} />
    ),
  },
  {
    header: 'Tokens',
    numeric: true,
    cell: (request: UsageRequest) => (
      <TwoLines main={tokens(request.input_tokens + request.output_tokens)} more={inAndOut(request)} />
    ),
  },
];

function PersonUsage({ everyone }: { everyone: boolean }) {
  const { userId = '' } = useParams();
  const [state, setState] = useState(startingFilters);
  const filters = filtersOf(state);
  const person = useQuery({ ...personUsageQuery(userId, filters), placeholderData: keepPreviousData });
  const back = everyone ? '/admin/usage' : '/teaching/usage';
  const name = person.data?.report.top_people[0]?.label ?? 'One person';
  const change = (next: FilterState) => {
    setState({ ...next, role: '', batch: '' });
  };
  return (
    <>
      <PageHead title={`${name}: token usage`} actions={<ButtonLink to={back}>Back to everyone</ButtonLink>} />
      <UsageFiltersBar state={state} onChange={change} everyone={false} />
      <QueryStatus query={person} loading="Loading this person's usage" failure="This person's usage could not be loaded">
        {(usage) => (
          <>
            <UsageOverview
              empty={usage.report.series.length === 0}
              numbers={<Totals totals={usage.report.totals} />}
              chart={
                <TokensPanel
                  title="Tokens over time"
                  label={`This person's tokens by ${usage.report.bucket}`}
                  series={usage.report.series}
                  from={usage.report.from}
                  to={usage.report.to}
                  bucket={usage.report.bucket}
                  actions={<BucketChoice state={state} onChange={change} />}
                />
              }
            />
            <Panel title="Budget">
              <div className={`grid items-start gap-x-12 gap-y-6 ${everyone && usage.budgets.length > 0 ? 'lg:grid-cols-2' : 'max-w-2xl'}`}>
                <BudgetList budgets={usage.budgets} enforced whose="theirs" />
                {everyone ? <BudgetActions user={usage.user_id} budgets={usage.budgets} /> : null}
              </div>
            </Panel>
            <div className="grid items-start gap-4 lg:grid-cols-2">
              <Panel title="By source" flush>
                <SliceTable caption="This person's tokens by source" heading="Source" rows={usage.report.by_source} />
              </Panel>
              <Panel title="By model" flush>
                <SliceTable caption="This person's tokens by model" heading="Model" rows={usage.report.by_model} />
              </Panel>
            </div>
            <Panel title="Latest requests" flush>
              {usage.recent.length === 0 ? (
                <QuietLine>No requests in this range.</QuietLine>
              ) : (
                <Table
                  caption="This person's latest requests"
                  rows={usage.recent}
                  rowKey={(request) => `${request.at}-${request.model}-${String(request.input_tokens)}`}
                  columns={requestColumns}
                />
              )}
            </Panel>
          </>
        )}
      </QueryStatus>
    </>
  );
}

export function AdminPersonUsagePage() {
  return <PersonUsage everyone />;
}

export function BatchPersonUsagePage() {
  return <PersonUsage everyone={false} />;
}
