import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { Link } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { Field, Select, TextInput } from '../../ui/Field';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { Segmented } from '../../ui/Segmented';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { useToasts } from '../../ui/toasts';
import { directoryQuery } from './api';
import {
  batchesQuery,
  budgetBookQuery,
  measureLabels,
  periodLabels,
  removeBudget,
  roleLabels,
  roles,
  saveBudget,
  tokens,
  type BudgetChange,
  type BudgetMeasure,
  type BudgetPeriod,
  type BudgetTarget,
  type TokenBudget,
} from './usageApi';
import { formatDateTime } from '../../ui/formatDate';

type Kind = BudgetTarget['kind'];

const kinds: readonly { value: Kind; label: string }[] = [
  { value: 'role', label: 'A role' },
  { value: 'batch', label: 'A batch' },
  { value: 'person', label: 'One person' },
];

const kindWords: Record<Kind, string> = { role: 'Role', batch: 'Batch', person: 'Person' };

const actionWords: Record<BudgetChange['action'], string> = {
  set: 'Set a budget',
  removed: 'Removed a budget',
  top_up: 'Added tokens',
  lifted: 'Changed a lifted cap',
};

interface Draft {
  kind: Kind;
  role: string;
  batch: string;
  person: string;
  period: BudgetPeriod;
  measure: BudgetMeasure;
  unlimited: boolean;
  limit: number;
  warn: number;
  reason: string;
}

const startingDraft: Draft = {
  kind: 'role',
  role: 'student',
  batch: '',
  person: '',
  period: 'day',
  measure: 'total',
  unlimited: false,
  limit: 50_000,
  warn: 80,
  reason: '',
};

function targetOf(draft: Draft): BudgetTarget | null {
  switch (draft.kind) {
    case 'role':
      return { kind: 'role', role: draft.role as (typeof roles)[number] };
    case 'batch':
      return draft.batch === '' ? null : { kind: 'batch', id: draft.batch };
    case 'person':
      return draft.person === '' ? null : { kind: 'person', id: draft.person };
  }
}

function limitWords(budget: TokenBudget) {
  return budget.limit_tokens === null ? 'No limit' : tokens(budget.limit_tokens);
}

function targetWords(budget: TokenBudget) {
  if (budget.target.kind === 'role') {
    return roleLabels[budget.target.role] ?? budget.target.role;
  }
  return budget.target_name;
}

function useBudgetChange<T>(change: (value: T) => Promise<unknown>, done: string) {
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  return useMutation({
    mutationFn: change,
    onSuccess: () => {
      void queryClient.invalidateQueries({ queryKey: budgetBookQuery.queryKey });
      show(done, 'ok');
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });
}

function TargetPicker({ draft, onChange }: { draft: Draft; onChange: (draft: Draft) => void }) {
  const batches = useQuery({ ...batchesQuery, enabled: draft.kind === 'batch' });
  const people = useQuery({ ...directoryQuery, enabled: draft.kind === 'person' });
  if (draft.kind === 'role') {
    return (
      <Field label="Role">
        {(control) => (
          <Select
            {...control}
            value={draft.role}
            options={roles.map((role) => ({ value: role, label: roleLabels[role] ?? role }))}
            onChange={(event) => {
              onChange({ ...draft, role: event.target.value });
            }}
          />
        )}
      </Field>
    );
  }
  const choices =
    draft.kind === 'batch'
      ? (batches.data ?? []).map((batch) => ({ value: batch.id, label: batch.name }))
      : (people.data ?? []).map((person) => ({ value: person.id, label: person.display_name }));
  const value = draft.kind === 'batch' ? draft.batch : draft.person;
  return (
    <Field label={draft.kind === 'batch' ? 'Batch' : 'Person'}>
      {(control) => (
        <Select
          {...control}
          value={value}
          options={[{ value: '', label: draft.kind === 'batch' ? 'Choose a batch' : 'Choose a person' }, ...choices]}
          onChange={(event) => {
            onChange(
              draft.kind === 'batch'
                ? { ...draft, batch: event.target.value }
                : { ...draft, person: event.target.value },
            );
          }}
        />
      )}
    </Field>
  );
}

function BudgetForm() {
  const [draft, setDraft] = useState<Draft>(startingDraft);
  const saving = useBudgetChange(saveBudget, 'The budget is saved.');
  const target = targetOf(draft);
  const needsReason = draft.kind === 'person' && draft.reason.trim() === '';
  const badLimit = !draft.unlimited && !(draft.limit >= 1);
  const badWarn = !(draft.warn >= 1 && draft.warn <= 99);

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (target === null) {
      return;
    }
    saving.mutate({
      target,
      period: draft.period,
      measure: draft.measure,
      limit_tokens: draft.unlimited ? null : draft.limit,
      warn_percent: draft.warn,
      reason: draft.reason.trim(),
    });
  }

  return (
    <form aria-label="Set a token budget" onSubmit={submit} className="flex flex-col gap-3">
      <Segmented
        label="The budget applies to"
        options={kinds}
        value={draft.kind}
        onChange={(kind) => {
          setDraft({ ...draft, kind });
        }}
      />
      <div className="grid grid-cols-[repeat(auto-fit,minmax(170px,1fr))] gap-3">
        <TargetPicker draft={draft} onChange={setDraft} />
        <Field label="Resets">
          {(control) => (
            <Select
              {...control}
              value={draft.period}
              options={[
                { value: 'day', label: 'Every day at midnight IST' },
                { value: 'month', label: 'On the 1st of each month' },
              ]}
              onChange={(event) => {
                setDraft({ ...draft, period: event.target.value as BudgetPeriod });
              }}
            />
          )}
        </Field>
        <Field label="Counts">
          {(control) => (
            <Select
              {...control}
              value={draft.measure}
              options={(['total', 'input', 'output'] as const).map((measure) => ({
                value: measure,
                label: measureLabels[measure],
              }))}
              onChange={(event) => {
                setDraft({ ...draft, measure: event.target.value as BudgetMeasure });
              }}
            />
          )}
        </Field>
        <Field label="Tokens allowed" error={badLimit ? 'Enter at least 1 token, or choose No limit.' : undefined}>
          {(control) => (
            <TextInput
              {...control}
              type="number"
              min={1}
              inputMode="numeric"
              disabled={draft.unlimited}
              value={draft.unlimited || Number.isNaN(draft.limit) ? '' : String(draft.limit)}
              onChange={(event) => {
                setDraft({ ...draft, limit: event.target.valueAsNumber });
              }}
            />
          )}
        </Field>
        <Field label="Warn at (%)" error={badWarn ? 'Choose a percentage from 1 to 99.' : undefined}>
          {(control) => (
            <TextInput
              {...control}
              type="number"
              min={1}
              max={99}
              inputMode="numeric"
              value={Number.isNaN(draft.warn) ? '' : String(draft.warn)}
              onChange={(event) => {
                setDraft({ ...draft, warn: event.target.valueAsNumber });
              }}
            />
          )}
        </Field>
        <Field
          label="Reason"
          hint={draft.kind === 'person' ? 'Needed for one person, for example an exam adjustment' : 'Optional'}
        >
          {(control) => (
            <TextInput
              {...control}
              value={draft.reason}
              onChange={(event) => {
                setDraft({ ...draft, reason: event.target.value });
              }}
            />
          )}
        </Field>
      </div>
      <label className="flex items-center gap-2 text-sm text-text">
        <input
          type="checkbox"
          className="size-4 accent-action"
          checked={draft.unlimited}
          onChange={(event) => {
            setDraft({ ...draft, unlimited: event.target.checked });
          }}
        />
        No limit: measure usage but never stop this {kindWords[draft.kind].toLowerCase()}
      </label>
      <p className="text-xs text-muted">
        {
          "A person's own budget beats their batch's, and a batch's beats their role's. Saving replaces the budget already set for the same target and period."
        }
      </p>
      <div>
        <Button
          type="submit"
          variant="primary"
          disabled={saving.isPending || target === null || needsReason || badLimit || badWarn}
        >
          Save budget
        </Button>
      </div>
    </form>
  );
}

function ChangeHistory({ changes }: { changes: readonly BudgetChange[] }) {
  if (changes.length === 0) {
    return <p className="p-4 text-sm text-muted">No budget has been changed yet.</p>;
  }
  return (
    <Table
      caption="Latest budget changes"
      rows={changes}
      rowKey={(change) => change.id}
      columns={[
        { header: 'When', cell: (change) => formatDateTime(change.changed_at) },
        { header: 'Who', cell: (change) => change.changed_by_name ?? change.changed_by },
        { header: 'What', cell: (change) => actionWords[change.action] },
        { header: 'Reason', cell: (change) => (change.reason === '' ? 'None given' : change.reason) },
      ]}
    />
  );
}

export default function BudgetsPage() {
  const book = useQuery(budgetBookQuery);
  const removing = useBudgetChange(removeBudget, 'The budget is removed.');
  return (
    <>
      <PageHead
        title="Token budgets"
        subtitle="Daily and monthly AI token budgets for each role, batch or person. People see what is left on their My usage page."
      />
      <QueryStatus query={book} loading="Loading the budgets" failure="The budgets could not be loaded">
        {(loaded) => (
          <div className="flex flex-col gap-4">
            <Panel title="Enforcement">
              <p className="flex flex-wrap items-center gap-2 text-sm text-text">
                {loaded.enforced ? <Pill tone="ok">Enforced</Pill> : <Pill tone="info">Measure only</Pill>}
                {loaded.enforced
                  ? 'People are warned once at their warning level and stopped when a budget runs out.'
                  : 'Usage is measured against the budgets, but nobody is warned or stopped.'}{' '}
                <Link to="/admin/settings/features" className="text-action">
                  Change this under Features: Enforce token budgets
                </Link>
              </p>
            </Panel>
            <Panel title="Budgets" flush>
              {loaded.budgets.length === 0 ? (
                <div className="p-4">
                  <EmptyState
                    title="No budgets yet"
                    detail="Without a budget, everyone may use the models as much as the gateway's caps allow."
                  />
                </div>
              ) : (
                <Table
                  caption="Token budgets"
                  rows={loaded.budgets}
                  rowKey={(budget) => budget.id}
                  columns={[
                    { header: 'Applies to', cell: (budget) => `${kindWords[budget.target.kind]}: ${targetWords(budget)}` },
                    { header: 'Period', cell: (budget) => periodLabels[budget.period] },
                    { header: 'Counts', cell: (budget) => measureLabels[budget.measure] },
                    { header: 'Tokens allowed', numeric: true, cell: limitWords },
                    { header: 'Warn at', numeric: true, cell: (budget) => `${String(budget.warn_percent)}%` },
                    { header: 'Reason', cell: (budget) => budget.reason },
                    {
                      header: 'Remove',
                      cell: (budget) => (
                        <Button
                          disabled={removing.isPending}
                          aria-label={`Remove the ${periodLabels[budget.period].toLowerCase()} budget for ${targetWords(budget)}`}
                          onClick={() => {
                            removing.mutate(budget.id);
                          }}
                        >
                          Remove
                        </Button>
                      ),
                    },
                  ]}
                />
              )}
            </Panel>
            <Panel title="Set a budget">
              <BudgetForm />
            </Panel>
            <Panel title="Change history" flush>
              <ChangeHistory changes={loaded.changes} />
            </Panel>
          </div>
        )}
      </QueryStatus>
    </>
  );
}
