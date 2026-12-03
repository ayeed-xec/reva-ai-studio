import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent } from 'react';
import { Button } from '../../ui/Button';
import { Field, Select, TextInput } from '../../ui/Field';
import { Panel } from '../../ui/Panel';
import { adminContactQuery } from '../../shell/useRights';
import { useToasts } from '../../ui/toasts';
import { saveSettings, settingsQuery, type AdminSettings, type PlatformSettings } from './api';
import { formatMoment, personName } from './people';

type NumberSetting = Exclude<keyof PlatformSettings, 'students_train_on_gpu' | 'admin_contact'>;
type Draft = Record<NumberSetting, string> & { students_train_on_gpu: boolean; admin_contact: string };

interface NumberSpec {
  key: NumberSetting;
  label: string;
  unit: string;
}

const gateway: readonly NumberSpec[] = [
  { key: 'student_in_flight_requests', label: 'Requests in flight per student', unit: 'requests' },
  { key: 'student_max_input_tokens', label: 'Input cap per request', unit: 'tokens' },
  { key: 'student_max_output_tokens', label: 'Output cap per request', unit: 'tokens' },
];

const classes: readonly NumberSpec[] = [
  { key: 'class_group_size', label: 'Class group size', unit: 'students' },
  { key: 'notebook_cpu_cores', label: 'Notebook CPU cores', unit: 'cores' },
  { key: 'notebook_memory_gib', label: 'Notebook memory', unit: 'GiB' },
];

const privacy: readonly NumberSpec[] = [{ key: 'prompt_retention_days', label: 'Prompt retention', unit: 'days' }];

const gpuChoices = [
  { value: 'no', label: 'No, CPU notebooks only' },
  { value: 'yes', label: 'Yes, on a booked slice' },
] as const;

function draftOf(settings: PlatformSettings): Draft {
  return {
    student_in_flight_requests: String(settings.student_in_flight_requests),
    student_max_input_tokens: String(settings.student_max_input_tokens),
    student_max_output_tokens: String(settings.student_max_output_tokens),
    class_group_size: String(settings.class_group_size),
    notebook_cpu_cores: String(settings.notebook_cpu_cores),
    notebook_memory_gib: String(settings.notebook_memory_gib),
    students_train_on_gpu: settings.students_train_on_gpu,
    prompt_retention_days: String(settings.prompt_retention_days),
    admin_contact: settings.admin_contact,
  };
}

function settingsOf(draft: Draft): PlatformSettings {
  return {
    student_in_flight_requests: Number(draft.student_in_flight_requests),
    student_max_input_tokens: Number(draft.student_max_input_tokens),
    student_max_output_tokens: Number(draft.student_max_output_tokens),
    class_group_size: Number(draft.class_group_size),
    notebook_cpu_cores: Number(draft.notebook_cpu_cores),
    notebook_memory_gib: Number(draft.notebook_memory_gib),
    students_train_on_gpu: draft.students_train_on_gpu,
    prompt_retention_days: Number(draft.prompt_retention_days),
    admin_contact: draft.admin_contact.trim(),
  };
}

function lastChange(view: AdminSettings): string {
  if (view.changed === null) {
    return 'Defaults are in force. Nobody has changed these settings yet.';
  }
  return `Last changed by ${personName(view.changed.by)} on ${formatMoment(view.changed.at)}.`;
}

export function SettingsForm({ view }: { view: AdminSettings }) {
  const queryClient = useQueryClient();
  const showToast = useToasts((state) => state.show);
  const [draft, setDraft] = useState(() => draftOf(view.settings));
  const save = useMutation({
    mutationFn: () => saveSettings(settingsOf(draft)),
    onSuccess: (saved) => {
      queryClient.setQueryData(settingsQuery.queryKey, saved);
      void queryClient.invalidateQueries({ queryKey: adminContactQuery.queryKey });
      showToast('Settings saved. The change is recorded in the audit log.', 'ok');
    },
  });

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    save.mutate();
  }

  function numberFields(specs: readonly NumberSpec[]) {
    return specs.map(({ key, label, unit }) => {
      const range = view.ranges[key];
      return (
        <Field key={key} label={label} hint={`Between ${String(range.min)} and ${String(range.max)} ${unit}.`}>
          {(control) => (
            <TextInput
              {...control}
              type="number"
              inputMode="numeric"
              step={1}
              min={range.min}
              max={range.max}
              required
              value={draft[key]}
              onChange={(event) => {
                setDraft({ ...draft, [key]: event.target.value });
              }}
            />
          )}
        </Field>
      );
    });
  }

  return (
    <form aria-label="Platform settings" onSubmit={submit} className="flex flex-col gap-4">
      <Panel title="Model gateway">
        <div className="grid gap-4 sm:grid-cols-3">{numberFields(gateway)}</div>
      </Panel>
      <Panel title="Classes and notebooks">
        <div className="grid gap-4 sm:grid-cols-2">
          {numberFields(classes)}
          <Field label="Students train on GPU in class">
            {(control) => (
              <Select
                {...control}
                options={gpuChoices}
                value={draft.students_train_on_gpu ? 'yes' : 'no'}
                onChange={(event) => {
                  setDraft({ ...draft, students_train_on_gpu: event.target.value === 'yes' });
                }}
              />
            )}
          </Field>
        </div>
      </Panel>
      <Panel title="Privacy">
        <div className="grid gap-4 sm:grid-cols-3">{numberFields(privacy)}</div>
      </Panel>
      <Panel title="Help for everyone">
        <Field
          label="How to reach the AI Lab administrators"
          hint="Shown at the bottom of every page, for example an email address or a room. Leave empty to show nothing."
        >
          {(control) => (
            <TextInput
              {...control}
              maxLength={200}
              value={draft.admin_contact}
              onChange={(event) => {
                setDraft({ ...draft, admin_contact: event.target.value });
              }}
            />
          )}
        </Field>
      </Panel>
      <div className="flex flex-wrap items-center justify-between gap-3">
        <p className="text-sm text-muted">{lastChange(view)}</p>
        <Button type="submit" variant="primary" disabled={save.isPending}>
          {save.isPending ? 'Saving settings' : 'Save settings'}
        </Button>
      </div>
      {save.error === null ? null : (
        <p role="alert" className="text-sm font-medium text-err">
          {save.error.message}
        </p>
      )}
    </form>
  );
}
