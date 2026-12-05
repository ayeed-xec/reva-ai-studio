import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useState, type FormEvent, type ReactNode } from 'react';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { Panel } from '../../ui/Panel';
import { useToasts } from '../../ui/toasts';
import { priorities, priorityLabels, queueQuery, saveSettings, settingsQuery, type GatewaySettings } from './api';
import { NumberField } from './NumberField';

function Group({ legend, about, children }: { legend: string; about?: string; children: ReactNode }) {
  return (
    <fieldset className="flex flex-col gap-3">
      <legend className="mb-2 text-sm font-semibold text-ink">{legend}</legend>
      {about === undefined ? null : <p className="-mt-1 text-sm text-muted">{about}</p>}
      <div className="grid grid-cols-[repeat(auto-fit,minmax(180px,1fr))] gap-3">{children}</div>
    </fieldset>
  );
}

function SettingsForm({ current }: { current: GatewaySettings }) {
  const [draft, setDraft] = useState(current);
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
    <form aria-label="Gateway settings" onSubmit={submit} className="flex flex-col gap-5">
      <Group legend="Throughput">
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
          label="Longest queue wait (seconds)"
          value={draft.queue_budget_seconds}
          onChange={(value) => {
            setDraft({ ...draft, queue_budget_seconds: value });
          }}
        />
      </Group>
      <Group
        legend="Slots each class may hold"
        about="A slot is one request the class model is answering. Of the requests in flight at once, each kind of work may hold at most this many, so a busy playground cannot crowd out a live class or graded work. When a class has used its slots, its next request waits in the queue."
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
      <Group legend="Default caps for labs">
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
      <Group legend="Lab limits in the playground">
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
      <div>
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
