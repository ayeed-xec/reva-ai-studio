import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useId, useState, type FormEvent, type ReactNode } from 'react';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { Panel } from '../../ui/Panel';
import { useToasts } from '../../ui/toasts';
import {
  priorities,
  priorityLabels,
  queueQuery,
  saveSettings,
  settingsQuery,
  type Caps,
  type GatewaySettings,
  type GatewaySettingsView,
  type ModelContext,
} from './api';
import { NumberField } from './NumberField';

interface GroupProps {
  legend: string;
  about?: string;
  note?: ReactNode;
  children: ReactNode;
}

function Group({ legend, about, note, children }: GroupProps) {
  const id = useId();
  return (
    <fieldset aria-labelledby={id} className="grid min-w-0 gap-x-10 gap-y-4 lg:grid-cols-[18rem_minmax(0,1fr)]">
      <div className="flex flex-col gap-1">
        <h3 id={id} className="text-base font-medium text-ink">
          {legend}
        </h3>
        {about === undefined ? null : <p className="text-sm text-muted">{about}</p>}
      </div>
      <div className="flex min-w-0 flex-col gap-4">
        <div className="grid items-end gap-x-4 gap-y-5 sm:grid-cols-2">{children}</div>
        {note}
      </div>
    </fieldset>
  );
}

function sameCaps(left: Caps, right: Caps) {
  return left.prompt_tokens === right.prompt_tokens && left.completion_tokens === right.completion_tokens;
}

function capsWarning(context: ModelContext | null, caps: Caps, saved: Caps, savedWarning: string | null) {
  if (context === null) {
    return null;
  }
  if (sameCaps(caps, saved)) {
    return savedWarning;
  }
  const together = caps.prompt_tokens + caps.completion_tokens;
  if (Number.isNaN(together) || together <= context.tokens) {
    return null;
  }
  return `The prompt cap and answer cap add up to ${String(together)} tokens, more than the ${String(context.tokens)} tokens ${context.model} reads at once. Answers will be shortened to fit what each prompt leaves; save to see how short they can get.`;
}

function CapsWarning({ warning }: { warning: string | null }) {
  if (warning === null) {
    return null;
  }
  return (
    <p role="status" className="rounded-box bg-warn-bg px-3 py-2 text-sm text-warn">
      {warning}
    </p>
  );
}

function contextNote(context: ModelContext | null) {
  if (context === null) {
    return 'The router did not say how many tokens the model reads at once, so these caps are not checked against it.';
  }
  return `${context.model} reads ${String(context.tokens)} tokens at once, prompt and answer together. Larger caps are allowed, but answers are shortened to fit what each prompt leaves.`;
}

function SettingsForm({ current }: { current: GatewaySettingsView }) {
  const {
    model_context: context,
    lab_caps_warning: labWarning,
    playground_caps_warning: playgroundWarning,
    ...saved
  } = current;
  const [draft, setDraft] = useState<GatewaySettings>(saved);
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const saving = useMutation({
    mutationFn: saveSettings,
    onSuccess: (saved) => {
      queryClient.setQueryData(settingsQuery.queryKey, saved);
      void queryClient.invalidateQueries({ queryKey: queueQuery.queryKey });
      show('Gateway settings saved. New requests use them at once.', 'ok');
    },
  });

  function submit(event: FormEvent<HTMLFormElement>) {
    event.preventDefault();
    saving.mutate(draft);
  }

  return (
    <form aria-label="Gateway settings" onSubmit={submit} className="flex flex-col gap-10 pt-2">
      <Group
        legend="Throughput"
        about="Requests that cannot be answered at once wait in a queue, and people take turns. A request is refused, with a time to try again, only when the queue or the person's share of it is full, or after the longest queue wait."
      >
        <NumberField
          label="Requests in flight at once"
          value={draft.max_in_flight}
          onChange={(value) => {
            setDraft({ ...draft, max_in_flight: value });
          }}
        />
        <NumberField
          label="Requests per person at once"
          value={draft.per_user_in_flight}
          onChange={(value) => {
            setDraft({ ...draft, per_user_in_flight: value });
          }}
        />
        <NumberField
          label="Requests waiting at once"
          value={draft.max_waiting}
          onChange={(value) => {
            setDraft({ ...draft, max_waiting: value });
          }}
        />
        <NumberField
          label="Requests waiting per person"
          value={draft.per_user_waiting}
          onChange={(value) => {
            setDraft({ ...draft, per_user_waiting: value });
          }}
        />
        <NumberField
          label="Longest queue wait (seconds)"
          value={draft.queue_budget_seconds}
          onChange={(value) => {
            setDraft({ ...draft, queue_budget_seconds: value });
          }}
        />
      </Group>
      <Group
        legend="Slots each class may hold"
        about="The most requests each kind of work may have in flight, so a busy playground cannot crowd out a live class. When its slots are used, the next request waits."
      >
        {priorities.map((priority) => (
          <NumberField
            key={priority}
            label={`${priorityLabels[priority]} slots`}
            value={draft.slots[priority]}
            onChange={(value) => {
              setDraft({ ...draft, slots: { ...draft.slots, [priority]: value } });
            }}
          />
        ))}
      </Group>
      <Group
        legend="Default caps for labs"
        about={contextNote(context)}
        note={<CapsWarning warning={capsWarning(context, draft.lab_caps, saved.lab_caps, labWarning)} />}
      >
        <NumberField
          label="Lab prompt cap (tokens)"
          value={draft.lab_caps.prompt_tokens}
          onChange={(value) => {
            setDraft({ ...draft, lab_caps: { ...draft.lab_caps, prompt_tokens: value } });
          }}
        />
        <NumberField
          label="Lab answer cap (tokens)"
          value={draft.lab_caps.completion_tokens}
          onChange={(value) => {
            setDraft({ ...draft, lab_caps: { ...draft.lab_caps, completion_tokens: value } });
          }}
        />
      </Group>
      <Group
        legend="Lab limits in the playground"
        about="Used outside labs, such as chat with a class model. Chat follows only the answer cap."
        note={
          <CapsWarning
            warning={capsWarning(context, draft.playground_caps, saved.playground_caps, playgroundWarning)}
          />
        }
      >
        <NumberField
          label="Playground prompt cap (tokens)"
          value={draft.playground_caps.prompt_tokens}
          onChange={(value) => {
            setDraft({ ...draft, playground_caps: { ...draft.playground_caps, prompt_tokens: value } });
          }}
        />
        <NumberField
          label="Playground answer cap (tokens)"
          value={draft.playground_caps.completion_tokens}
          onChange={(value) => {
            setDraft({ ...draft, playground_caps: { ...draft.playground_caps, completion_tokens: value } });
          }}
        />
      </Group>
      {saving.isError ? (
        <p role="alert" className="text-sm font-medium text-err">
          {saving.error.message}
        </p>
      ) : null}
      <div className="flex justify-end">
        <Button type="submit" variant="primary" disabled={saving.isPending}>
          Save settings
        </Button>
      </div>
    </form>
  );
}

export function SettingsPanel() {
  const settings = useQuery(settingsQuery);
  return (
    <Panel title="Limits and default caps">
      <QueryStatus query={settings} loading="Loading the settings" failure="The gateway settings could not be loaded">
        {(current) => <SettingsForm key={JSON.stringify(current)} current={current} />}
      </QueryStatus>
    </Panel>
  );
}
