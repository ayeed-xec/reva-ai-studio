import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { Link } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { ConfirmButton } from '../../ui/Dialog';
import { Select, TextInput } from '../../ui/Field';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { Segmented } from '../../ui/Segmented';
import { SettingRow } from '../../ui/SettingRow';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { useToasts } from '../../ui/toasts';
import { directoryQuery } from './api';
import { SettingField } from './SettingField';
import { RowAction, TwoLines } from './UsageViews';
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
import { useUnsaved } from '../../shell/unsaved';

type Kind = BudgetTarget['kind'];

const kinds: readonly { value: Kind; label: string }[] = [
  { value: 'role', label: 'A role' },
  { value: 'batch', label: 'A batch' },
  { value: 'person', label: 'One person' },
];

const kindWords: Record<Kind, string> = { role: 'Role', batch: 'Batch', person: 'Person' };

const removalEffect: Record<Kind, string> = {
  role: 'People with this role have no limit for this period, unless they or their batch have a budget of their own.',
  batch: 'People in this batch go back to the budget of their role, if it has one.',
  person: "This person goes back to their batch's budget, or else their role's, if there is one.",
};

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
      <Select
        aria-label="Role"
        value={draft.role}
        options={roles.map((role) => ({ value: role, label: roleLabels[role] ?? role }))}
        onChange={(event) => {
          onChange({ ...draft, role: event.target.value });
        }}
      />
    );
  }
  const forBatch = draft.kind === 'batch';
  const choices = forBatch
    ? (batches.data ?? []).map((batch) => ({ value: batch.id, label: batch.name }))
    : (people.data ?? []).map((person) => ({ value: person.id, label: person.display_name }));
  return (
    <Select
      aria-label={forBatch ? 'Batch' : 'Person'}
      value={forBatch ? draft.batch : draft.person}
      options={[{ value: '', label: forBatch ? 'Choose a batch' : 'Choose a person' }, ...choices]}
      onChange={(event) => {
        onChange(forBatch ? { ...draft, batch: event.target.value } : { ...draft, person: event.target.value });
      }}
    />
  );
}

function BudgetForm() {
  const [draft, setDraft] = useState<Draft>(startingDraft);
  const [kept, setKept] = useState<Draft>(startingDraft);
  useUnsaved(JSON.stringify(draft) !== JSON.stringify(kept));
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
    }, {
      onSuccess: () => {
        setKept(draft);
      },
    });
  }

  return (
    <form aria-label="Set a token budget" onSubmit={submit}>
      <SettingRow
        title="Applies to"
        detail="A person's own budget is used before their batch's, and a batch's before their role's."
      >
        <Segmented
          label="The budget applies to"
          options={kinds}
          value={draft.kind}
          onChange={(kind) => {
            setDraft({ ...draft, kind });
          }}
        />
        <div className="w-full">
          <TargetPicker draft={draft} onChange={setDraft} />
        </div>
      </SettingRow>
      <SettingField
        title="Tokens allowed"
        detail={`With no limit, usage is measured but this ${kindWords[draft.kind].toLowerCase()} is never stopped.`}
        error={badLimit ? 'Enter at least 1 token, or choose No limit.' : undefined}
      >
        {(control) => (
          <>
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
            <label className="flex items-center gap-2 py-1 text-sm text-text">
              <input
                type="checkbox"
                className="size-4 accent-action"
                checked={draft.unlimited}
                onChange={(event) => {
                  setDraft({ ...draft, unlimited: event.target.checked });
                }}
              />
              No limit
            </label>
          </>
        )}
      </SettingField>
      <SettingField title="Counts">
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
      </SettingField>
      <SettingField title="Resets">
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
      </SettingField>
      <SettingField title="Warn at (%)" error={badWarn ? 'Choose a percentage from 1 to 99.' : undefined}>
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
      </SettingField>
      <SettingField
        title="Reason"
        detail={draft.kind === 'person' ? 'Needed for one person, for example an exam adjustment.' : 'Optional.'}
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
      </SettingField>
      <div className="flex flex-wrap items-center justify-end gap-x-6 gap-y-3 pt-4">
        <p className="text-sm text-muted">Saving replaces the budget already set for the same target and period.</p>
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
    return <p className="text-sm text-muted">No budget has been changed yet.</p>;
  }
  return (
    <Panel title="Change history" flush>
      <Table
        caption="Latest budget changes"
        rows={changes}
        rowKey={(change) => change.id}
        columns={[
          {
            header: 'Change',
            cell: (change) => (
              <TwoLines
                main={actionWords[change.action]}
                more={change.reason === '' ? 'No reason given' : change.reason}
              />
            ),
          },
          {
            header: 'Changed by',
            cell: (change) => (
              <TwoLines main={change.changed_by_name ?? change.changed_by} more={formatDateTime(change.changed_at)} />
            ),
          },
        ]}
      />
    </Panel>
  );
}

const perPeriod: Record<BudgetPeriod, string> = { day: 'a day', month: 'a month' };

function budgetName(budget: TokenBudget) {
  const kind = kindWords[budget.target.kind];
  return <TwoLines main={targetWords(budget)} more={budget.reason === '' ? kind : `${kind}. ${budget.reason}`} />;
}

function allowance(budget: TokenBudget) {
  return (
    <TwoLines
      main={budget.limit_tokens === null ? `No ${periodLabels[budget.period].toLowerCase()} limit` : `${tokens(budget.limit_tokens)} ${perPeriod[budget.period]}`}
      more={`${measureLabels[budget.measure]}, warns at ${String(budget.warn_percent)}%`}
    />
  );
}

export default function BudgetsPage() {
  const book = useQuery(budgetBookQuery);
  const removing = useBudgetChange(removeBudget, 'The budget is removed.');
  return (
    <>
      <PageHead title="Token budgets" subtitle="People see what is left of their budget on their My usage page." />
      <QueryStatus query={book} loading="Loading the budgets" failure="The budgets could not be loaded">
        {(loaded) => (
          <>
            <div className="rounded-lg bg-bg px-6 shadow-cell">
              <SettingRow
                title="Enforcement"
                detail={
                  loaded.enforced
                    ? 'People are warned once at their warning level and stopped when a budget runs out.'
                    : 'Usage is measured against the budgets, but nobody is warned or stopped.'
                }
              >
                <span className="self-start md:self-end">
                  {loaded.enforced ? <Pill tone="ok">Enforced</Pill> : <Pill tone="info">Measure only</Pill>}
                </span>
                <Link to="/admin/settings/features" className="text-sm text-action">
                  Change Enforce token budgets in Features
                </Link>
              </SettingRow>
            </div>
            {loaded.budgets.length === 0 ? (
              <EmptyState
                title="No budgets yet"
                detail="Until you set one below, everyone may use the models as much as the class model limits allow."
              />
            ) : (
              <Panel title="Budgets" flush>
                <Table
                  caption="Token budgets"
                  rows={loaded.budgets}
                  rowKey={(budget) => budget.id}
                  columns={[
                    { header: 'Applies to', cell: budgetName },
                    { header: 'Tokens allowed', cell: allowance },
                    {
                      header: 'Action',
                      numeric: true,
                      cell: (budget) => (
                        <RowAction>
                          <ConfirmButton
                            size="sm"
                            danger
                            disabled={removing.isPending}
                            title={`Remove the ${periodLabels[budget.period].toLowerCase()} budget for ${targetWords(budget)}?`}
                            detail={removalEffect[budget.target.kind]}
                            confirm="Remove budget"
                            aria-label={`Remove the ${periodLabels[budget.period].toLowerCase()} budget for ${targetWords(budget)}`}
                            onConfirm={() => {
                              removing.mutate(budget.id);
                            }}
                          >
                            Remove
                          </ConfirmButton>
                        </RowAction>
                      ),
                    },
                  ]}
                />
              </Panel>
            )}
            <Panel title="Set a budget">
              <BudgetForm />
            </Panel>
            <ChangeHistory changes={loaded.changes} />
          </>
        )}
      </QueryStatus>
    </>
  );
}
