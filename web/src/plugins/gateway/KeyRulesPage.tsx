import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useId, useState, type FormEvent } from 'react';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { Field, TextInput } from '../../ui/Field';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { SettingRow } from '../../ui/SettingRow';
import { useToasts } from '../../ui/toasts';
import { accessKeyGuideQuery } from './api';
import { keySettingsQuery, saveKeySettings, type AccessKeyRange, type AccessKeySettings } from './keysApi';
import { WholeSetting } from './SettingField';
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

interface RuleSwitchProps {
  title: string;
  about: string;
  on: boolean;
  onChange: (on: boolean) => void;
}

function RuleSwitch({ title, about, on, onChange }: RuleSwitchProps) {
  return (
    <SettingRow title={title} detail={about}>
      <button
        type="button"
        role="switch"
        aria-checked={on}
        aria-label={title}
        onClick={() => {
          onChange(!on);
        }}
        className="flex h-10 items-center gap-3 self-start rounded-pill text-sm font-medium text-ink md:self-end"
      >
        {on ? 'On' : 'Off'}
        <span
          aria-hidden="true"
          className={`flex h-6 w-11 items-center rounded-pill p-0.5 motion-safe:transition-colors ${on ? 'justify-end bg-ok' : 'justify-start bg-line-strong'}`}
        >
          <span className="size-5 rounded-pill bg-bg shadow-card" />
        </span>
      </button>
    </SettingRow>
  );
}

function RulesForm({ saved }: { saved: AccessKeySettings }) {
  const [draft, setDraft] = useState(() => draftOf(saved));
  const budgetsId = useId();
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
    <form aria-label="Access key rules" onSubmit={submit} className="flex flex-col gap-7" noValidate>
      <Panel title="Keys">
        <WholeSetting
          title="Keys per person"
          detail="The most working keys one person may hold at a time."
          value={draft.keysPerPerson}
          error={errors.keysPerPerson}
          onChange={(keysPerPerson) => {
            set({ keysPerPerson });
          }}
        />
        <WholeSetting
          title="Usual key lifetime (days)"
          detail="Chosen for a person unless they pick something else."
          value={draft.defaultDays}
          error={errors.defaultDays}
          onChange={(defaultDays) => {
            set({ defaultDays });
          }}
        />
        <WholeSetting
          title="Longest key lifetime (days)"
          detail="Nobody can create a key that works longer than this."
          value={draft.maxDays}
          error={errors.maxDays}
          onChange={(maxDays) => {
            set({ maxDays });
          }}
        />
      </Panel>
      <Panel
        title="How much a key may use"
        description="Counts only requests made with access keys, not the Chat page or lab notebooks."
      >
        <WholeSetting
          title="Requests a minute for each key"
          detail="A key that sends more is asked to wait and try again."
          value={draft.requestsPerMinute}
          error={errors.requestsPerMinute}
          onChange={(requestsPerMinute) => {
            set({ requestsPerMinute });
          }}
        />
        <fieldset aria-labelledby={budgetsId} className="flex min-w-0 flex-col gap-5 pt-5">
          <div className="flex flex-col gap-1">
            <h3 id={budgetsId} className="text-base font-medium text-ink">
              Tokens a day for each person
            </h3>
            <p className="max-w-[60ch] text-sm text-muted">
              Input and output tokens together, across all of a person&apos;s keys, counted from midnight India time.
              Leave a box empty for no limit.
            </p>
          </div>
          <div className="grid gap-x-4 gap-y-5 sm:grid-cols-2 lg:grid-cols-3">
            {saved.role_budgets.map((budget) => (
              <Field key={budget.role} label={`${budget.name}: tokens a day`} error={budgetErrors[budget.role]}>
                {(control) => (
                  <TextInput
                    {...control}
                    inputMode="numeric"
                    placeholder="No limit"
                    value={draft.budgets[budget.role] ?? ''}
                    onChange={(event) => {
                      set({ budgets: { ...draft.budgets, [budget.role]: event.target.value } });
                    }}
                  />
                )}
              </Field>
            ))}
          </div>
        </fieldset>
      </Panel>
      <Panel title="Classes come first">
        <RuleSwitch
          title="Class work goes before access keys"
          about="When the model is busy, live classes, graded labs and the tutor are answered first, in that order. One turn in five still goes to the longest-waiting access-key or Playground request. When off, access-key requests wait with graded lab work. Queue places shown to people are estimates."
          on={draft.labPriority}
          onChange={(labPriority) => {
            set({ labPriority });
          }}
        />
        <RuleSwitch
          title="Pause student keys during restricted labs"
          about="While a confirmed lab that limits or turns off AI help is running, the keys of everyone enrolled in its batch are refused until it ends, whatever other roles they hold. People who teach that batch or plan labs are not affected. AI chat and the Playground follow their own settings."
          on={draft.pauseInRestrictedLabs}
          onChange={(pauseInRestrictedLabs) => {
            set({ pauseInRestrictedLabs });
          }}
        />
      </Panel>
      {saving.isError ? (
        <p role="alert" className="text-sm font-medium text-err">
          {saving.error.message}
        </p>
      ) : null}
      <div className="flex justify-end">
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
        subtitle="Access keys let people use the studio models from their own code and tools."
      />
      <QueryStatus query={settings} loading="Loading the access key rules" failure="The access key rules could not be loaded">
        {(saved) => <RulesForm saved={saved} />}
      </QueryStatus>
    </>
  );
}
