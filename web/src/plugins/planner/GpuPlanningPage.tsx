import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useId, useState, type FormEvent, type ReactNode } from 'react';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { Dialog, DialogActions, ReasonDialog } from '../../ui/Dialog';
import { Field, Select, TextInput, type ControlProps } from '../../ui/Field';
import { PageHead } from '../../ui/PageHead';
import { Panel } from '../../ui/Panel';
import { Meter } from '../../ui/Meter';
import { Pill } from '../../ui/Pill';
import { SettingRow } from '../../ui/SettingRow';
import { Tabs } from '../../ui/Tabs';
import { EmptyState } from '../../ui/states';
import { GpuImportDialog } from './GpuImportDialog';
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
import { useUnsaved } from '../../shell/unsaved';

type Role = PlannerGpu['role'];

const roleChoices: readonly { value: Role; label: string }[] = [
  { value: 'student_lab', label: 'Student labs' },
  { value: 'research', label: 'Research' },
  { value: 'ai_answers', label: 'AI answers' },
  { value: 'unassigned', label: 'Not assigned yet' },
];

function messageOf(error: unknown): string {
  return error instanceof Error ? error.message : 'The change could not be saved.';
}

function useRefresh() {
  const queryClient = useQueryClient();
  return () => queryClient.invalidateQueries({ queryKey: ['planner'] });
}

const emptyGpu: PlannerGpuForm = { id: '', node: '', gpuIndex: 0, memoryGb: 96, role: 'student_lab', inService: true };

function AddGpuDialog({ onClose }: { onClose: () => void }) {
  const refresh = useRefresh();
  const showToast = useToasts((state) => state.show);
  const [form, setForm] = useState(emptyGpu);
  const add = useMutation({
    mutationFn: () => addGpu(form),
    onSuccess: async () => {
      await refresh();
      showToast('GPU added with its shares. The change is recorded in the audit log.', 'ok');
      onClose();
    },
  });
  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    add.mutate();
  }
  return (
    <Dialog title="Add a GPU" description="Its shares are made from the planning settings." onClose={onClose} wide>
      <form aria-label="Add a GPU" onSubmit={submit} className="flex flex-col gap-5">
        <div className="grid gap-x-6 gap-y-5 sm:grid-cols-2">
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
        </div>
        {add.isError ? <p role="alert" className="text-sm text-err">{messageOf(add.error)}</p> : null}
        <DialogActions>
          <Button onClick={onClose}>Cancel</Button>
          <Button type="submit" variant="primary" disabled={add.isPending}>
            Add GPU
          </Button>
        </DialogActions>
      </form>
    </Dialog>
  );
}

interface PendingChange {
  booked: number;
  what: string;
  apply: (overrideReason: string | null) => void;
}

function GpuCard({ gpu }: { gpu: PlannerGpu }) {
  const refresh = useRefresh();
  const showToast = useToasts((state) => state.show);
  const [error, setError] = useState<string | null>(null);
  const [pending, setPending] = useState<PendingChange | null>(null);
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
  const guarded = (change: PendingChange) => {
    if (change.booked === 0) {
      change.apply(null);
    } else {
      setPending(change);
    }
  };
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
      description={`${String(gpu.memoryGb)} GB, ${String(gpu.shares.length)} ${gpu.shares.length === 1 ? 'share' : 'shares'}`}
      actions={<Pill tone={gpu.inService ? 'ok' : 'warn'}>{gpu.inService ? 'In service' : 'Out of service'}</Pill>}
    >
      <div className="divide-y divide-line">
        <SettingRow title="Used for" detail="Saved as soon as you choose.">
          <div className="w-full">
            <Select
              aria-label={`Role of ${gpu.id}`}
              options={roleChoices}
              value={gpu.role}
              disabled={run.isPending}
              onChange={(event) => { run.mutate(() => editGpu({ ...base, role: event.target.value as Role })); }}
            />
          </div>
        </SettingRow>
        <SettingRow title="Service" detail="A GPU out of service takes no new turns. Confirmed turns are kept.">
          <Button
            variant={gpu.inService ? 'dangerOutline' : 'secondary'}
            disabled={run.isPending}
            onClick={() => {
              if (gpu.inService) {
                guarded({
                  booked,
                  what: 'This GPU',
                  apply: (reason) => { run.mutate(() => editGpu({ ...base, inService: false, overrideReason: reason })); },
                });
              } else {
                run.mutate(() => editGpu({ ...base, inService: true, overrideReason: null }));
              }
            }}
          >
            {gpu.inService ? 'Take out of service' : 'Put in service'}
          </Button>
        </SettingRow>
        <SettingRow title="Shares" detail="Make them again after the share size or count changes in the planning settings.">
          <Button
            disabled={run.isPending}
            onClick={() => {
              guarded({
                booked,
                what: 'A share that would change',
                apply: (reason) => { run.mutate(() => regenerateShares(gpu.id, { overrideReason: reason })); },
              });
            }}
          >
            Make shares from settings
          </Button>
        </SettingRow>
      </div>
      <ul aria-label={`Shares of ${gpu.id}`} className="flex flex-col divide-y divide-line/70 rounded-lg bg-bg shadow-cell">
        {gpu.shares.map((share) => (
          <li
            key={share.id}
            className="grid grid-cols-[1fr_auto] items-center gap-x-4 gap-y-1 px-5 py-3.5 text-sm sm:grid-cols-[minmax(8rem,1fr)_5rem_minmax(10rem,1.4fr)_7.5rem_auto]"
          >
            <span className="font-medium text-ink">{share.id}</span>
            <span className="font-mono text-xs text-muted tabular-nums max-sm:order-3 max-sm:col-span-2">{`${String(share.memoryGb)} GB`}</span>
            <span className="flex items-center gap-2 text-muted max-sm:order-4 max-sm:col-span-2">
              <span className="flex w-16 shrink-0">
                <Meter label={`Share of the confirmed turns ahead on ${gpu.id} held by ${share.id}`} value={share.bookedTurns} max={Math.max(1, booked)} />
              </span>
              {`${String(share.bookedTurns)} of ${String(booked)} confirmed turns ahead`}
            </span>
            <span className="max-sm:order-2 max-sm:justify-self-end">
              <Pill tone={share.inService ? 'ok' : 'warn'}>{share.inService ? 'In service' : 'Out of service'}</Pill>
            </span>
            <span className="max-sm:order-5 max-sm:col-span-2 sm:justify-self-end">
              <Button
                size="sm"
                disabled={run.isPending}
                aria-label={share.inService ? `Take ${share.id} out of service` : `Put ${share.id} in service`}
                onClick={() => {
                  if (share.inService) {
                    guarded({
                      booked: share.bookedTurns,
                      what: 'This share',
                      apply: (reason) => {
                        run.mutate(() => changeShare(share.id, { inService: false, overrideReason: reason }));
                      },
                    });
                  } else {
                    run.mutate(() => changeShare(share.id, { inService: true, overrideReason: null }));
                  }
                }}
              >
                {share.inService ? 'Take out' : 'Put back'}
              </Button>
            </span>
          </li>
        ))}
      </ul>
      {error === null ? null : (
        <p role="alert" className="mt-3 text-sm text-err">
          {error}
        </p>
      )}
      {pending === null ? null : (
        <ReasonDialog
          title="Give a reason to go ahead"
          detail={`${pending.what} has ${String(pending.booked)} confirmed turns now or later. They are kept, not cancelled.`}
          label="Reason"
          hint="Recorded in the audit log with your name."
          confirm="Go ahead"
          onClose={() => { setPending(null); }}
          onConfirm={(reason) => {
            const change = pending;
            setPending(null);
            change.apply(reason);
          }}
        />
      )}
    </Panel>
  );
}

function GpusTab() {
  const gpus = useQuery(gpusQuery);
  const [open, setOpen] = useState<'import' | 'add' | null>(null);
  const close = () => {
    setOpen(null);
  };
  const empty = gpus.data?.length === 0;
  const actions = (
    <>
      <Button
        variant={empty ? 'primary' : 'secondary'}
        onClick={() => {
          setOpen('import');
        }}
      >
        Import from cluster
      </Button>
      <Button
        onClick={() => {
          setOpen('add');
        }}
      >
        Add a GPU
      </Button>
    </>
  );
  return (
    <div className="flex flex-col gap-5 pt-2">
      {gpus.isPending || empty ? null : <div className="flex flex-wrap justify-end gap-2">{actions}</div>}
      <QueryStatus query={gpus} loading="Loading the GPUs" failure="The GPUs could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <EmptyState title="No GPUs yet" detail="Import them from the cluster, or add the first one by hand." action={actions} />
          ) : (
            <div className="flex flex-col gap-6">
              {list.map((gpu) => (
                <GpuCard key={gpu.id} gpu={gpu} />
              ))}
            </div>
          )
        }
      </QueryStatus>
      {open === 'import' ? <GpuImportDialog onClose={close} /> : null}
      {open === 'add' ? <AddGpuDialog onClose={close} /> : null}
    </div>
  );
}

interface SettingFieldProps {
  title: string;
  label?: string;
  hint: string;
  error?: string | undefined;
  children: (control: ControlProps & { 'aria-label': string }) => ReactNode;
}

function SettingField({ title, label = title, hint, error, children }: SettingFieldProps) {
  const id = useId();
  return (
    <SettingRow title={title} detail={<span id={`${id}-hint`}>{hint}</span>}>
      {children({
        id,
        'aria-label': label,
        'aria-describedby': error === undefined ? `${id}-hint` : `${id}-hint ${id}-error`,
        'aria-invalid': error !== undefined,
      })}
      {error === undefined ? null : (
        <p id={`${id}-error`} className="text-xs font-medium text-err">
          {error}
        </p>
      )}
    </SettingRow>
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
  policy?: boolean;
}

const numberGroups: readonly { title: string; specs: readonly NumberSpec[] }[] = [
  {
    title: 'GPUs and shares',
    specs: [
      { key: 'labGpus', label: 'GPUs for student labs', min: 0, max: 64, unit: 'GPUs' },
      { key: 'researchGpus', label: 'GPUs for research', min: 0, max: 64, unit: 'GPUs' },
      { key: 'aiAnswerGpus', label: 'GPUs for AI answers', min: 0, max: 64, unit: 'GPUs' },
      { key: 'shareGb', label: 'Memory of one share', min: 1, max: 4096, unit: 'GB' },
      { key: 'sharesPerLabGpu', label: 'Shares on each lab GPU', min: 1, max: 64, unit: 'shares' },
    ],
  },
  {
    title: 'Turns',
    specs: [
      { key: 'changeoverMinutes', label: 'Changeover between turns', min: 0, max: 60, unit: 'minutes' },
      { key: 'gpuNoticeMinutes', label: 'Notice before a GPU turn', min: 0, max: 600, unit: 'minutes' },
      { key: 'missedTurnMinutes', label: 'A turn counts as missed after', min: 0, max: 600, unit: 'minutes' },
      { key: 'disconnectHoldMinutes', label: 'Seat held after a disconnect', min: 0, max: 600, unit: 'minutes' },
      { key: 'memoryMarginPercent', label: 'Memory margin', min: 0, max: 200, unit: 'percent' },
      { key: 'timeMarginPercent', label: 'Time margin', min: 0, max: 200, unit: 'percent' },
    ],
  },
  {
    title: 'Requests',
    specs: [
      { key: 'practiceMinutesPerWeek', label: 'Practice time per student', min: 0, max: 10080, unit: 'minutes a week', policy: true },
      { key: 'requestHorizonDays', label: 'How far ahead people may ask', min: 1, max: 180, unit: 'days' },
      { key: 'maxOpenRequests', label: 'Open requests per person', min: 1, max: 50, unit: 'requests' },
      { key: 'approvalThresholdPercent', label: 'Default approval threshold', min: 1, max: 100, unit: 'percent' },
    ],
  },
  {
    title: 'Live class and attendance',
    specs: [
      { key: 'stuckIdleMinutes', label: 'Live class: stuck after no activity for', min: 1, max: 120, unit: 'minutes' },
      { key: 'stuckFailedRuns', label: 'Live class: stuck after failing runs', min: 1, max: 50, unit: 'runs' },
      { key: 'stuckFailureWindowMinutes', label: 'Live class: failing runs counted over', min: 1, max: 120, unit: 'minutes' },
      { key: 'attendanceFinalAfterMinutes', label: 'Attendance becomes final after a lab ends', min: 0, max: 1440, unit: 'minutes' },
    ],
  },
];

const numberSpecs = numberGroups.flatMap((group) => group.specs);

const confirmed = 'Confirmed default';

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
  function flag(key: 'labsBorrowResearchGpu' | 'markAiCells' | 'editableOnCpuUntilDue', title: string) {
    return (
      <SettingField title={title} hint={confirmed}>
        {(control) => (
          <div className="w-full md:w-44">
            <Select
              {...control}
              options={yesNo}
              value={draft[key] ? 'yes' : 'no'}
              onChange={(event) => { setDraft({ ...draft, [key]: event.target.value === 'yes' }); }}
            />
          </div>
        )}
      </SettingField>
    );
  }
  const wrong = Object.keys(errors).length;
  const changed = JSON.stringify(draft) !== JSON.stringify(settings);
  useUnsaved(changed);
  return (
    <form aria-label="Planning settings" onSubmit={submit} className="flex flex-col gap-6 pt-2">
      <Panel title="Lab policy" description="Confirmed by the university. Change these only if the policy changes.">
        <div className="divide-y divide-line">
          {flag('labsBorrowResearchGpu', 'Labs may borrow the research GPU')}
          <SettingField title="AI help in labs" hint={confirmed}>
            {(control) => (
              <div className="w-full md:w-44">
                <Select
                  {...control}
                  options={[
                    { value: 'full', label: 'Full help' },
                    { value: 'hints', label: 'Hints only' },
                    { value: 'off', label: 'Off' },
                  ]}
                  value={draft.aiHelpDefault}
                  onChange={(event) => { setDraft({ ...draft, aiHelpDefault: event.target.value as PlannerSettings['aiHelpDefault'] }); }}
                />
              </div>
            )}
          </SettingField>
          {flag('markAiCells', 'Mark cells written with AI help')}
          {flag('editableOnCpuUntilDue', 'Notebooks stay editable on CPU until the due date')}
        </div>
      </Panel>
      {numberGroups.map((group) => (
        <Panel key={group.title} title={group.title}>
          <div className="divide-y divide-line">
            {group.specs.map((spec) => (
              <SettingField
                key={spec.key}
                title={spec.label}
                hint={`${spec.policy === true ? `${confirmed}. ` : ''}Between ${String(spec.min)} and ${String(spec.max)}.`}
                error={errors[spec.key]}
              >
                {(control) => (
                  <div className="flex items-center gap-3">
                    <div className="w-24">
                      <TextInput
                        {...control}
                        type="number"
                        inputMode="numeric"
                        step={1}
                        value={String(draft[spec.key])}
                        onChange={(event) => { setDraft({ ...draft, [spec.key]: Number(event.target.value) }); }}
                      />
                    </div>
                    <span className="w-28 text-sm text-muted">{spec.unit}</span>
                  </div>
                )}
              </SettingField>
            ))}
          </div>
        </Panel>
      ))}
      {save.isError ? <p role="alert" className="text-sm text-err">{messageOf(save.error)}</p> : null}
      <div className="sticky bottom-4 z-10 flex max-w-full items-center gap-4 self-end rounded-pill bg-bg p-2 shadow-raised">
        <p aria-live="polite" className="pl-4 text-sm text-muted empty:hidden">
          {wrong > 0
            ? `${String(wrong)} ${wrong === 1 ? 'value is' : 'values are'} out of range`
            : changed
              ? 'Changes not saved yet'
              : ''}
        </p>
        <Button type="submit" variant="primary" disabled={save.isPending || wrong > 0}>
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
      className="flex flex-col gap-5 pt-2"
    >
      <Panel
        title="Who needs approval"
        description="Automatic confirms a booking at once while GPU time in use stays below the threshold. Manual always waits for an admin."
      >
        <div className="divide-y divide-line">
          {rules.map((rule, index) => {
            const label = ruleRoles.find(({ key }) => key === rule.roleKey)?.label ?? rule.roleKey;
            const bad = !Number.isInteger(rule.thresholdPercent) || rule.thresholdPercent < 1 || rule.thresholdPercent > 100;
            return (
              <SettingField
                key={rule.roleKey}
                title={label}
                label={`Approval for ${label}`}
                hint="Threshold between 1 and 100 percent."
                error={bad ? 'Must be between 1 and 100.' : undefined}
              >
                {({ 'aria-invalid': invalidThreshold, 'aria-describedby': describedBy, ...control }) => (
                  <div className="flex items-center gap-3">
                    <div className="w-36">
                      <Select
                        {...control}
                        options={[
                          { value: 'automatic', label: 'Automatic' },
                          { value: 'manual', label: 'Manual' },
                        ]}
                        value={rule.mode}
                        onChange={(event) => { update(index, { ...rule, mode: event.target.value as ApprovalRule['mode'] }); }}
                      />
                    </div>
                    <div className="w-20">
                      <TextInput
                        aria-label={`Threshold for ${label}`}
                        aria-describedby={describedBy}
                        aria-invalid={invalidThreshold}
                        type="number"
                        step={1}
                        value={String(rule.thresholdPercent)}
                        onChange={(event) => { update(index, { ...rule, thresholdPercent: Number(event.target.value) }); }}
                      />
                    </div>
                    <span className="text-sm text-muted">percent</span>
                  </div>
                )}
              </SettingField>
            );
          })}
        </div>
      </Panel>
      {save.isError ? <p role="alert" className="text-sm text-err">{messageOf(save.error)}</p> : null}
      <div className="flex justify-end">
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
        subtitle="What each GPU is used for, how it is shared and who approves bookings. Every change is in the audit log."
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
