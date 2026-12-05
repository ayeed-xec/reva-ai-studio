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
import { BudgetList, SliceTable, TokensChart, TotalsRow } from './UsageViews';
import { UsageFiltersBar, filtersOf, startingFilters } from './UsageFiltersBar';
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
    <form aria-label="Change this person's budget" onSubmit={submit} className="flex flex-col gap-3">
      <p className="text-sm text-muted">
        A top-up or a lifted cap lasts until the budget resets at midnight IST. Both are written to the change history.
      </p>
      <div className="grid grid-cols-[repeat(auto-fit,minmax(160px,1fr))] gap-3">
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
      {failure === null ? null : (
        <p role="alert" className="text-sm font-medium text-err">
          {failure.message}
        </p>
      )}
      <div className="flex flex-wrap gap-2">
        <Button type="submit" variant="primary" disabled={busy || reason.trim() === '' || !(extra > 0)}>
          Add tokens
        </Button>
        <Button
          disabled={busy || reason.trim() === ''}
          onClick={() => {
            lifting.mutate(current?.lifted !== true);
          }}
        >
          {current?.lifted === true ? 'Put the cap back' : 'Lift the cap'}
        </Button>
      </div>
    </form>
  );
}

const requestColumns = [
  { header: 'When', cell: (request: UsageRequest) => formatDateTime(request.at) },
  { header: 'Source', cell: (request: UsageRequest) => sourceLabels[request.source] },
  { header: 'Model', cell: (request: UsageRequest) => request.model },
  { header: 'Result', cell: (request: UsageRequest) => outcomes[request.outcome] ?? request.outcome },
  { header: 'Input tokens', numeric: true, cell: (request: UsageRequest) => tokens(request.input_tokens) },
  { header: 'Output tokens', numeric: true, cell: (request: UsageRequest) => tokens(request.output_tokens) },
];

function PersonUsage({ everyone }: { everyone: boolean }) {
  const { userId = '' } = useParams();
  const [state, setState] = useState(startingFilters);
  const filters = filtersOf(state);
  const person = useQuery({ ...personUsageQuery(userId, filters), placeholderData: keepPreviousData });
  const back = everyone ? '/admin/usage' : '/teaching/usage';
  const name = person.data?.report.top_people[0]?.label ?? 'One person';
  return (
    <>
      <PageHead
        title={`${name}: token usage`}
        subtitle="Every request this person made, by model and source, and the budgets that apply to them."
        actions={<ButtonLink to={back}>Back to everyone</ButtonLink>}
      />
      <div className="flex flex-col gap-4">
        <UsageFiltersBar
          state={state}
          onChange={(next) => {
            setState({ ...next, role: '', batch: '' });
          }}
          everyone={false}
        />
        <QueryStatus query={person} loading="Loading this person's usage" failure="This person's usage could not be loaded">
          {(usage) => (
            <div className="flex flex-col gap-4">
              <Panel title="Budget">
                <div className="flex flex-col gap-4">
                  <BudgetList budgets={usage.budgets} enforced whose="theirs" />
                  {everyone ? <BudgetActions user={usage.user_id} budgets={usage.budgets} /> : null}
                </div>
              </Panel>
              <TotalsRow label="In this range" totals={usage.report.totals} />
              <Panel title="Tokens over time">
                <TokensChart
                  label={`This person's tokens by ${usage.report.bucket}`}
                  series={usage.report.series}
                  from={usage.report.from}
                  to={usage.report.to}
                />
              </Panel>
              <div className="grid gap-4 lg:grid-cols-2">
                <Panel title="By model" flush>
                  <SliceTable caption="This person's tokens by model" heading="Model" rows={usage.report.by_model} />
                </Panel>
                <Panel title="By source" flush>
                  <SliceTable caption="This person's tokens by source" heading="Source" rows={usage.report.by_source} />
                </Panel>
              </div>
              <Panel title="Latest requests" flush>
                {usage.recent.length === 0 ? (
                  <p className="p-4 text-sm text-muted">No requests in this range.</p>
                ) : (
                  <Table
                    caption="This person's latest requests"
                    rows={usage.recent}
                    rowKey={(request) => `${request.at}-${request.model}-${String(request.input_tokens)}`}
                    columns={requestColumns}
                  />
                )}
              </Panel>
            </div>
          )}
        </QueryStatus>
      </div>
    </>
  );
}

export function AdminPersonUsagePage() {
  return <PersonUsage everyone />;
}

export function BatchPersonUsagePage() {
  return <PersonUsage everyone={false} />;
}
