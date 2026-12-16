import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { Field, Select, TextInput } from '../../ui/Field';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Pill } from '../../ui/Pill';
import { Tabs } from '../../ui/Tabs';
import { useToasts } from '../../ui/toasts';
import {
  addGpu,
  approvalRulesQuery,
  changeShare,
  editGpu,
  gpusQuery,
  plannerSettingsQuery,
  regenerateShares,
  saveApprovalRules,
  savePlannerSettings,
  type ApprovalRule,
  type PlannerGpu,
  type PlannerGpuForm,
  type PlannerSettings,
} from './api';

type Role = PlannerGpu['role'];

const roleChoices: readonly { value: Role; label: string }[] = [
  { value: 'student_lab', label: 'Student labs' },
  { value: 'research', label: 'Research' },
  { value: 'ai_answers', label: 'AI answers' },
];

function roleLabel(role: Role): string {
  return roleChoices.find((choice) => choice.value === role)?.label ?? role;
}

function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : 'The change could not be saved.';
}

function useRefresh() {
  const queryClient = useQueryClient();
  return () => queryClient.invalidateQueries({ queryKey: ['planner'] });
}

const emptyGpu: PlannerGpuForm = { id: '', node: '', gpuIndex: 0, memoryGb: 96, role: 'student_lab', inService: true };

function AddGpu() {
  const refresh = useRefresh();
  const showToast = useToasts((state) => state.show);
  const [form, setForm] = useState(emptyGpu);
  const add = useMutation({
    mutationFn: () => addGpu(form),
    onSuccess: async () => {
      setForm(emptyGpu);
      await refresh();
      showToast('GPU added with its shares. The change is recorded in the audit log.', 'ok');
    },
  });
  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    add.mutate();
  }
  return (
    <form aria-label="Add a GPU" onSubmit={submit} className="grid gap-3 sm:grid-cols-3">
      <Field label="GPU name" hint="Lowercase letters, digits and dashes, for example lab-a.">
        {(control) => (
          <TextInput
            {...control}
            required
            pattern="[a-z0-9][a-z0-9-]{0,31}"
            value={form.id}
            onChange={(event) => { setForm({ ...form, id: event.target.value }); }}
          />
        )}
      </Field>
      <Field label="Node">
        {(control) => (
          <TextInput {...control} required value={form.node} onChange={(event) => { setForm({ ...form, node: event.target.value }); }} />
        )}
      </Field>
      <Field label="GPU number on the node">
        {(control) => (
          <TextInput
            {...control}
            type="number"
            min={0}
            required
            value={String(form.gpuIndex)}
            onChange={(event) => { setForm({ ...form, gpuIndex: Number(event.target.value) }); }}
          />
        )}
      </Field>
      <Field label="Memory (GB)">
        {(control) => (
          <TextInput
            {...control}
            type="number"
            min={1}
            max={4096}
            required
            value={String(form.memoryGb)}
            onChange={(event) => { setForm({ ...form, memoryGb: Number(event.target.value) }); }}
          />
        )}
      </Field>
      <Field label="Role">
        {(control) => (
          <Select
            {...control}
            options={roleChoices}
            value={form.role}
            onChange={(event) => { setForm({ ...form, role: event.target.value as Role }); }}
          />
        )}
      </Field>
      <div className="flex items-end">
        <Button type="submit" variant="primary" disabled={add.isPending}>
          Add GPU
        </Button>
      </div>
      {add.isError ? <p className="text-sm text-err sm:col-span-3">{messageOf(add.error)}</p> : null}
    </form>
  );
}

function askReason(booked: number, what: string): string | null {
  if (booked === 0) {
    return '';
  }
  const reason = window.prompt(
    `${what} has ${String(booked)} confirmed turns now or later. They are kept, not cancelled. Give a reason to go ahead; it is recorded in the audit log.`,
  );
  return reason === null || reason.trim() === '' ? null : reason.trim();
}

function GpuCard({ gpu }: { gpu: PlannerGpu }) {
  const refresh = useRefresh();
  const showToast = useToasts((state) => state.show);
  const [error, setError] = useState<string | null>(null);
  const booked = gpu.shares.reduce((sum, share) => sum + share.bookedTurns, 0);
  const run = useMutation({
    mutationFn: (action: () => Promise<PlannerGpu>) => action(),
    onSuccess: async () => {
      setError(null);
      await refresh();
      showToast('Saved. The change is recorded in the audit log.', 'ok');
    },
    onError: (failure) => { setError(messageOf(failure)); },
  });
  const base: PlannerGpuForm = {
    id: gpu.id,
    node: gpu.node,
    gpuIndex: gpu.gpuIndex,
    memoryGb: gpu.memoryGb,
    role: gpu.role,
    inService: gpu.inService,
  };
  return (
    <Panel
      title={`${gpu.id} on ${gpu.node}, GPU ${String(gpu.gpuIndex)}`}
      actions={<Pill tone={gpu.inService ? 'ok' : 'warn'}>{gpu.inService ? 'In service' : 'Out of service'}</Pill>}
    >
      <div className="flex flex-wrap items-end gap-3">
        <Field label={`Role of ${gpu.id}`}>
          {(control) => (
            <Select
              {...control}
              options={roleChoices}
              value={gpu.role}
              onChange={(event) => { run.mutate(() => editGpu({ ...base, role: event.target.value as Role })); }}
            />
          )}
        </Field>
        <Button
          onClick={() => {
            const reason = gpu.inService ? askReason(booked, 'This GPU') : '';
            if (reason !== null) {
              run.mutate(() => editGpu({ ...base, inService: !gpu.inService, overrideReason: reason || null }));
            }
          }}
        >
          {gpu.inService ? 'Take out of service' : 'Put in service'}
        </Button>
        <Button
          onClick={() => {
            const reason = askReason(booked, 'A share that would change');
            if (reason !== null) {
              run.mutate(() => regenerateShares(gpu.id, { overrideReason: reason || null }));
            }
          }}
        >
          Make shares from settings
        </Button>
      </div>
      <p className="mt-2 text-sm text-muted">
        {`${String(gpu.memoryGb)} GB, used for ${roleLabel(gpu.role).toLowerCase()}.`}
      </p>
      <ul aria-label={`Shares of ${gpu.id}`} className="mt-3 flex flex-col gap-2">
        {gpu.shares.map((share) => (
          <li key={share.id} className="flex flex-wrap items-center gap-3 text-sm">
            <span className="font-medium">{share.id}</span>
            <span>{`${String(share.memoryGb)} GB`}</span>
            <span>{`${String(share.bookedTurns)} confirmed turns ahead`}</span>
            <Pill tone={share.inService ? 'ok' : 'warn'}>{share.inService ? 'In service' : 'Out of service'}</Pill>
            <Button
              onClick={() => {
                const reason = share.inService ? askReason(share.bookedTurns, 'This share') : '';
                if (reason !== null) {
                  run.mutate(() =>
                    changeShare(share.id, { inService: !share.inService, overrideReason: reason || null }),
                  );
                }
              }}
            >
              {share.inService ? `Take ${share.id} out of service` : `Put ${share.id} in service`}
            </Button>
          </li>
        ))}
      </ul>
      {error === null ? null : (
        <p role="alert" className="mt-2 text-sm text-err">
          {error}
        </p>
      )}
    </Panel>
  );
}

function GpusTab() {
  const gpus = useQuery(gpusQuery);
  return (
    <div className="flex flex-col gap-4">
      <QueryStatus query={gpus} loading="Loading the GPUs" failure="The GPUs could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <p className="text-sm text-muted">No GPUs yet. Add the first one below.</p>
          ) : (
            <div className="flex flex-col gap-4">
              {list.map((gpu) => (
                <GpuCard key={gpu.id} gpu={gpu} />
              ))}
            </div>
          )
        }
      </QueryStatus>
      <Panel title="Add a GPU">
        <AddGpu />
      </Panel>
    </div>
  );
}

type NumberKey = {
  [K in keyof PlannerSettings]: PlannerSettings[K] extends number ? K : never;
}[keyof PlannerSettings];

interface NumberSpec {
  key: NumberKey;
  label: string;
  min: number;
  max: number;
  unit: string;
  awaiting?: boolean;
}

const numberSpecs: readonly NumberSpec[] = [
  { key: 'labGpus', label: 'GPUs for student labs', min: 0, max: 64, unit: 'GPUs' },
  { key: 'researchGpus', label: 'GPUs for research', min: 0, max: 64, unit: 'GPUs' },
  { key: 'aiAnswerGpus', label: 'GPUs for AI answers', min: 0, max: 64, unit: 'GPUs' },
  { key: 'shareGb', label: 'Memory of one share', min: 1, max: 4096, unit: 'GB' },
  { key: 'sharesPerLabGpu', label: 'Shares on each lab GPU', min: 1, max: 64, unit: 'shares' },
  { key: 'changeoverMinutes', label: 'Changeover between turns', min: 0, max: 60, unit: 'minutes' },
  { key: 'memoryMarginPercent', label: 'Memory margin', min: 0, max: 200, unit: 'percent' },
  { key: 'timeMarginPercent', label: 'Time margin', min: 0, max: 200, unit: 'percent' },
  { key: 'gpuNoticeMinutes', label: 'Notice before a GPU turn', min: 0, max: 600, unit: 'minutes' },
  { key: 'missedTurnMinutes', label: 'A turn counts as missed after', min: 0, max: 600, unit: 'minutes' },
  { key: 'disconnectHoldMinutes', label: 'Seat held after a disconnect', min: 0, max: 600, unit: 'minutes' },
  { key: 'practiceMinutesPerWeek', label: 'Practice time per student', min: 0, max: 10080, unit: 'minutes a week', awaiting: true },
  { key: 'requestHorizonDays', label: 'How far ahead people may ask', min: 1, max: 180, unit: 'days' },
  { key: 'maxOpenRequests', label: 'Open requests per person', min: 1, max: 50, unit: 'requests' },
  { key: 'approvalThresholdPercent', label: 'Default approval threshold', min: 1, max: 100, unit: 'percent' },
];

const awaiting = 'Awaiting confirmation';

function rangeErrors(draft: PlannerSettings): Partial<Record<NumberKey, string>> {
  const errors: Partial<Record<NumberKey, string>> = {};
  for (const spec of numberSpecs) {
    const value = draft[spec.key];
    if (!Number.isInteger(value) || value < spec.min || value > spec.max) {
      errors[spec.key] = `Must be between ${String(spec.min)} and ${String(spec.max)}.`;
    }
  }
  return errors;
}

function SettingsForm({ settings }: { settings: PlannerSettings }) {
  const queryClient = useQueryClient();
  const showToast = useToasts((state) => state.show);
  const [draft, setDraft] = useState(settings);
  const errors = rangeErrors(draft);
  const save = useMutation({
    mutationFn: () => savePlannerSettings(draft),
    onSuccess: (saved) => {
      queryClient.setQueryData(plannerSettingsQuery.queryKey, saved);
      showToast('Planning settings saved. The change is recorded in the audit log.', 'ok');
    },
  });
  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    if (Object.keys(errors).length === 0) {
      save.mutate();
    }
  }
  const yesNo = [
    { value: 'yes', label: 'Yes' },
    { value: 'no', label: 'No' },
  ] as const;
  function flag(key: 'labsBorrowResearchGpu' | 'markAiCells' | 'editableOnCpuUntilDue', label: string, hint: string) {
    return (
      <Field label={label} hint={hint}>
        {(control) => (
          <Select
            {...control}
            options={yesNo}
            value={draft[key] ? 'yes' : 'no'}
            onChange={(event) => { setDraft({ ...draft, [key]: event.target.value === 'yes' }); }}
          />
        )}
      </Field>
    );
  }
  return (
    <form aria-label="Planning settings" onSubmit={submit} className="flex flex-col gap-4">
      <Panel title="Choices awaiting confirmation">
        <p className="mb-3 text-sm text-muted">
          These four defaults have not been confirmed yet. They are in force until someone changes them.
        </p>
        <div className="grid gap-4 sm:grid-cols-2">
          {flag('labsBorrowResearchGpu', 'Labs may borrow the research GPU', awaiting)}
          <Field label="AI help in labs" hint={awaiting}>
            {(control) => (
              <Select
                {...control}
                options={[
                  { value: 'full', label: 'Full help' },
                  { value: 'hints', label: 'Hints only' },
                  { value: 'off', label: 'Off' },
                ]}
                value={draft.aiHelpDefault}
                onChange={(event) => { setDraft({ ...draft, aiHelpDefault: event.target.value as PlannerSettings['aiHelpDefault'] }); }
                }
              />
            )}
          </Field>
          {flag('markAiCells', 'Mark cells written with AI help', awaiting)}
          {flag('editableOnCpuUntilDue', 'Notebooks stay editable on CPU until the due date', awaiting)}
        </div>
      </Panel>
      <Panel title="GPUs, shares and turns">
        <div className="grid gap-4 sm:grid-cols-2">
          {numberSpecs.map((spec) => (
            <Field
              key={spec.key}
              label={spec.label}
              hint={`${spec.awaiting === true ? `${awaiting}. ` : ''}Between ${String(spec.min)} and ${String(spec.max)} ${spec.unit}.`}
              error={errors[spec.key]}
            >
              {(control) => (
                <TextInput
                  {...control}
                  type="number"
                  inputMode="numeric"
                  step={1}
                  value={String(draft[spec.key])}
                  onChange={(event) => { setDraft({ ...draft, [spec.key]: Number(event.target.value) }); }}
                />
              )}
            </Field>
          ))}
        </div>
      </Panel>
      {save.isError ? <p role="alert" className="text-sm text-err">{messageOf(save.error)}</p> : null}
      <div>
        <Button type="submit" variant="primary" disabled={save.isPending || Object.keys(errors).length > 0}>
          Save planning settings
        </Button>
      </div>
    </form>
  );
}

function SettingsTab() {
  const settings = useQuery(plannerSettingsQuery);
  return (
    <QueryStatus query={settings} loading="Loading the planning settings" failure="The planning settings could not be loaded">
      {(view) => <SettingsForm settings={view} />}
    </QueryStatus>
  );
}

const ruleRoles: readonly { key: string; label: string }[] = [
  { key: 'faculty', label: 'Mentors' },
  { key: 'student', label: 'Students' },
  { key: 'researcher', label: 'Researchers' },
  { key: 'admin', label: 'Admins' },
];

function rulesOf(saved: readonly ApprovalRule[]): ApprovalRule[] {
  const known = ruleRoles.map(
    ({ key }) => saved.find((rule) => rule.roleKey === key) ?? { roleKey: key, mode: 'manual' as const, thresholdPercent: 85 },
  );
  return [...known, ...saved.filter((rule) => !ruleRoles.some(({ key }) => key === rule.roleKey))];
}

function RulesForm({ saved }: { saved: readonly ApprovalRule[] }) {
  const queryClient = useQueryClient();
  const showToast = useToasts((state) => state.show);
  const [rules, setRules] = useState(() => rulesOf(saved));
  const invalid = rules.some((rule) => !Number.isInteger(rule.thresholdPercent) || rule.thresholdPercent < 1 || rule.thresholdPercent > 100);
  const save = useMutation({
    mutationFn: () => saveApprovalRules(rules),
    onSuccess: (next) => {
      queryClient.setQueryData(approvalRulesQuery.queryKey, next);
      showToast('Approval rules saved. The change is recorded in the audit log.', 'ok');
    },
  });
  function update(index: number, rule: ApprovalRule) {
    setRules(rules.map((item, at) => (at === index ? rule : item)));
  }
  return (
    <form
      aria-label="Approval rules"
      onSubmit={(event) => {
        event.preventDefault();
        if (!invalid) {
          save.mutate();
        }
      }}
      className="flex flex-col gap-4"
    >
      <Panel title="Automatic or manual approval">
        <p className="mb-3 text-sm text-muted">
          Automatic approval confirms a booking straight away while the GPUs stay below the threshold. Manual approval
          always waits for an admin.
        </p>
        <div className="flex flex-col gap-4">
          {rules.map((rule, index) => {
            const label = ruleRoles.find(({ key }) => key === rule.roleKey)?.label ?? rule.roleKey;
            const bad = !Number.isInteger(rule.thresholdPercent) || rule.thresholdPercent < 1 || rule.thresholdPercent > 100;
            return (
              <div key={rule.roleKey} className="grid gap-3 sm:grid-cols-2">
                <Field label={`Approval for ${label}`}>
                  {(control) => (
                    <Select
                      {...control}
                      options={[
                        { value: 'automatic', label: 'Automatic' },
                        { value: 'manual', label: 'Manual' },
                      ]}
                      value={rule.mode}
                      onChange={(event) => { update(index, { ...rule, mode: event.target.value as ApprovalRule['mode'] }); }}
                    />
                  )}
                </Field>
                <Field
                  label={`Threshold for ${label}`}
                  hint="Between 1 and 100 percent of GPU time in use."
                  error={bad ? 'Must be between 1 and 100.' : undefined}
                >
                  {(control) => (
                    <TextInput
                      {...control}
                      type="number"
                      step={1}
                      value={String(rule.thresholdPercent)}
                      onChange={(event) => { update(index, { ...rule, thresholdPercent: Number(event.target.value) }); }}
                    />
                  )}
                </Field>
              </div>
            );
          })}
        </div>
      </Panel>
      {save.isError ? <p role="alert" className="text-sm text-err">{messageOf(save.error)}</p> : null}
      <div>
        <Button type="submit" variant="primary" disabled={save.isPending || invalid}>
          Save approval rules
        </Button>
      </div>
    </form>
  );
}

function RulesTab() {
  const rules = useQuery(approvalRulesQuery);
  return (
    <QueryStatus query={rules} loading="Loading the approval rules" failure="The approval rules could not be loaded">
      {(saved) => <RulesForm saved={saved} />}
    </QueryStatus>
  );
}

export default function GpuPlanningPage() {
  return (
    <>
      <PageHead
        title="GPU and planning"
        subtitle="Which GPUs serve labs, research and AI answers, how lab GPUs are split into shares, and how bookings are approved. Every change is recorded in the audit log."
      />
      <Tabs
        label="GPU and planning"
        tabs={[
          { id: 'gpus', label: 'GPUs and shares', panel: <GpusTab /> },
          { id: 'settings', label: 'Planning settings', panel: <SettingsTab /> },
          { id: 'approval', label: 'Approval', panel: <RulesTab /> },
        ]}
      />
    </>
  );
}
