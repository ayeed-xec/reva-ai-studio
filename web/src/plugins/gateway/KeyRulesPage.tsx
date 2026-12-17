import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { Field, TextInput } from '../../ui/Field';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { useToasts } from '../../ui/toasts';
import { accessKeyGuideQuery } from './api';
import { keySettingsQuery, saveKeySettings, type AccessKeyRange, type AccessKeySettings } from './keysApi';
import { tokens } from './usageApi';

interface Draft {
  defaultDays: string;
  maxDays: string;
  keysPerPerson: string;
  requestsPerMinute: string;
  labPriority: boolean;
  pauseInRestrictedLabs: boolean;
  budgets: Record<string, string>;
}

function draftOf(saved: AccessKeySettings): Draft {
  return {
    defaultDays: String(saved.default_lifetime_days),
    maxDays: String(saved.max_lifetime_days),
    keysPerPerson: String(saved.keys_per_person),
    requestsPerMinute: String(saved.requests_per_minute),
    labPriority: saved.lab_priority,
    pauseInRestrictedLabs: saved.pause_in_restricted_labs,
    budgets: Object.fromEntries(
      saved.role_budgets.map((budget) => [budget.role, budget.daily_tokens === null ? '' : String(budget.daily_tokens)]),
    ),
  };
}

function whole(text: string): number | null {
  return /^\d+$/.test(text.trim()) ? Number(text.trim()) : null;
}

function problem(text: string, range: AccessKeyRange, unit: string): string | undefined {
  const value = whole(text);
  if (value === null || value < range.min || value > range.max) {
    return `Enter a whole number from ${tokens(range.min)} to ${tokens(range.max)} ${unit}.`;
  }
  return undefined;
}

function budgetProblem(text: string, range: AccessKeyRange): string | undefined {
  return text.trim() === '' ? undefined : problem(text, range, 'tokens');
}

interface WholeFieldProps {
  label: string;
  hint: string;
  value: string;
  error: string | undefined;
  onChange: (value: string) => void;
}

function WholeField({ label, hint, value, error, onChange }: WholeFieldProps) {
  return (
    <Field label={label} hint={hint} error={error}>
      {(control) => (
        <TextInput
          {...control}
          inputMode="numeric"
          value={value}
          onChange={(event) => {
            onChange(event.target.value);
          }}
        />
      )}
    </Field>
  );
}

interface RuleSwitchProps {
  title: string;
  about: string;
  on: boolean;
  onChange: (on: boolean) => void;
}

function RuleSwitch({ title, about, on, onChange }: RuleSwitchProps) {
  return (
    <div className="flex flex-wrap items-start justify-between gap-3 rounded-box border border-line p-3">
      <div className="min-w-0 max-w-prose">
        <p className="text-sm font-semibold text-ink">{title}</p>
        <p className="mt-0.5 text-sm text-muted">{about}</p>
      </div>
      <button
        type="button"
        role="switch"
        aria-checked={on}
        aria-label={title}
        onClick={() => {
          onChange(!on);
        }}
        className={`flex items-center gap-2 rounded-box border px-2.5 py-1 text-sm font-medium ${on ? 'border-ok text-ok' : 'border-line-strong text-muted'}`}
      >
        <span aria-hidden="true" className={`inline-block h-3 w-3 rounded-full ${on ? 'bg-ok' : 'bg-line-strong'}`} />
        {on ? 'On' : 'Off'}
      </button>
    </div>
  );
}

function RulesForm({ saved }: { saved: AccessKeySettings }) {
  const [draft, setDraft] = useState(() => draftOf(saved));
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const { ranges } = saved;
  const saving = useMutation({
    mutationFn: saveKeySettings,
    onSuccess: (now) => {
      queryClient.setQueryData(keySettingsQuery.queryKey, now);
      void queryClient.invalidateQueries({ queryKey: accessKeyGuideQuery.queryKey });
      setDraft(draftOf(now));
      show('Access key rules saved. New keys and new requests follow them at once.', 'ok');
    },
  });
  const set = (change: Partial<Draft>) => {
    setDraft({ ...draft, ...change });
  };
  const defaultDays = whole(draft.defaultDays);
  const maxDays = whole(draft.maxDays);
  const errors = {
    defaultDays:
      problem(draft.defaultDays, ranges.lifetime_days, 'days') ??
      (defaultDays !== null && maxDays !== null && defaultDays > maxDays
        ? 'The usual lifetime cannot be longer than the longest lifetime.'
        : undefined),
    maxDays: problem(draft.maxDays, ranges.lifetime_days, 'days'),
    keysPerPerson: problem(draft.keysPerPerson, ranges.keys_per_person, 'keys'),
    requestsPerMinute: problem(draft.requestsPerMinute, ranges.requests_per_minute, 'requests'),
  };
  const budgetErrors = Object.fromEntries(
    saved.role_budgets.map((budget) => [budget.role, budgetProblem(draft.budgets[budget.role] ?? '', ranges.daily_tokens)]),
  );
  const wrong = [...Object.values(errors), ...Object.values(budgetErrors)].some((error) => error !== undefined);

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (wrong) {
      return;
    }
    saving.mutate({
      default_lifetime_days: Number(draft.defaultDays),
      max_lifetime_days: Number(draft.maxDays),
      keys_per_person: Number(draft.keysPerPerson),
      requests_per_minute: Number(draft.requestsPerMinute),
      lab_priority: draft.labPriority,
      pause_in_restricted_labs: draft.pauseInRestrictedLabs,
      role_budgets: saved.role_budgets.map((budget) => ({
        role: budget.role,
        daily_tokens: whole(draft.budgets[budget.role] ?? ''),
      })),
    });
  }

  return (
    <form aria-label="Access key rules" onSubmit={submit} className="flex flex-col gap-4" noValidate>
      <Panel title="Keys" description="How many keys a person may hold and how long a key works.">
        <div className="grid grid-cols-[repeat(auto-fit,minmax(220px,1fr))] gap-3">
          <WholeField
            label="Keys per person"
            hint="The most working keys one person may hold at a time."
            value={draft.keysPerPerson}
            error={errors.keysPerPerson}
            onChange={(keysPerPerson) => {
              set({ keysPerPerson });
            }}
          />
          <WholeField
            label="Usual key lifetime (days)"
            hint="Chosen for a person unless they pick something else."
            value={draft.defaultDays}
            error={errors.defaultDays}
            onChange={(defaultDays) => {
              set({ defaultDays });
            }}
          />
          <WholeField
            label="Longest key lifetime (days)"
            hint="Nobody can create a key that works longer than this."
            value={draft.maxDays}
            error={errors.maxDays}
            onChange={(maxDays) => {
              set({ maxDays });
            }}
          />
        </div>
      </Panel>
      <Panel
        title="How much a key may use"
        description="These limits count only requests made with access keys, not the Chat page or lab notebooks."
      >
        <div className="flex flex-col gap-4">
          <div className="grid grid-cols-[repeat(auto-fit,minmax(220px,1fr))] gap-3">
            <WholeField
              label="Requests a minute for each key"
              hint="A key that sends more is asked to wait and try again."
              value={draft.requestsPerMinute}
              error={errors.requestsPerMinute}
              onChange={(requestsPerMinute) => {
                set({ requestsPerMinute });
              }}
            />
          </div>
          <fieldset className="flex flex-col gap-3">
            <legend className="mb-2 text-sm font-semibold text-ink">Tokens a day for each person, by role</legend>
            <p className="-mt-1 text-sm text-muted">
              Input and output tokens together, across all of a person&apos;s keys, counted from midnight India time.
              Leave a box empty for no limit.
            </p>
            <div className="grid grid-cols-[repeat(auto-fit,minmax(220px,1fr))] gap-3">
              {saved.role_budgets.map((budget) => (
                <WholeField
                  key={budget.role}
                  label={`${budget.name}: tokens a day`}
                  hint="Empty means no limit."
                  value={draft.budgets[budget.role] ?? ''}
                  error={budgetErrors[budget.role]}
                  onChange={(value) => {
                    set({ budgets: { ...draft.budgets, [budget.role]: value } });
                  }}
                />
              ))}
            </div>
          </fieldset>
        </div>
      </Panel>
      <Panel title="Classes come first" description="How access keys behave while a class is using the model.">
        <div className="flex flex-col gap-3">
          <RuleSwitch
            title="Class work goes before access keys"
            about="When the model is busy, live classes, graded labs and the tutor are answered before access-key requests, in that order. Key requests still move: while class work is waiting, one turn in five goes to the longest-waiting access-key or Playground request. Off, access-key requests wait with graded lab work. Queue places shown to people are estimates."
            on={draft.labPriority}
            onChange={(labPriority) => {
              set({ labPriority });
            }}
          />
          <RuleSwitch
            title="Pause student keys during restricted labs"
            about="While a confirmed lab of a batch someone is enrolled in is running, and that lab limits AI help to hints and explanations or turns it off, their personal access keys are refused until the lab ends, whatever other roles they hold. People who teach that batch or plan labs are not affected. AI chat and the Playground in the studio follow their own settings."
            on={draft.pauseInRestrictedLabs}
            onChange={(pauseInRestrictedLabs) => {
              set({ pauseInRestrictedLabs });
            }}
          />
        </div>
      </Panel>
      {saving.isError ? (
        <p role="alert" className="text-sm font-medium text-err">
          {saving.error.message}
        </p>
      ) : null}
      <div>
        <Button type="submit" variant="primary" disabled={wrong || saving.isPending}>
          Save access key rules
        </Button>
      </div>
    </form>
  );
}

export default function KeyRulesPage() {
  const settings = useQuery(keySettingsQuery);
  return (
    <>
      <PageHead
        title="Access key rules"
        subtitle="Access keys let people use the studio models from their own code and tools such as opencode. Set how long keys last, how many a person may hold, and how much they may use."
      />
      <QueryStatus query={settings} loading="Loading the access key rules" failure="The access key rules could not be loaded">
        {(saved) => <RulesForm saved={saved} />}
      </QueryStatus>
    </>
  );
}
