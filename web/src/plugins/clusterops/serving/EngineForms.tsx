import { useState, type FormEvent } from 'react';
import { Button } from '../../../ui/Button';
import { Field, Select, TextInput } from '../../../ui/Field';
import { Panel } from '../../../ui/Panel';
import type { ClusterAction, ClusterEngine, ClusterEngineModel, ClusterTier } from '../api';

const parsers = [
  { value: '', label: 'Off' },
  { value: 'hermes', label: 'hermes (Qwen and most others)' },
  { value: 'llama3_json', label: 'llama3_json (Llama 3)' },
  { value: 'mistral', label: 'mistral (Mistral)' },
];

export interface ModelDraft {
  modelUrl: string;
  servedName: string;
  memory: string;
  longest: string;
  parser: string;
  template: string;
  embedding: boolean;
}

function number(text: string) {
  return text.trim() === '' ? null : Number(text);
}

function optional(text: string) {
  return text.trim() === '' ? null : text.trim();
}

function model(engine: string, draft: ModelDraft): ClusterEngineModel {
  return {
    engine: engine.trim(),
    model_url: draft.modelUrl.trim(),
    served_name: draft.servedName.trim(),
    gpu_memory_percent: number(draft.memory),
    longest_request: number(draft.longest),
    tool_parser: optional(draft.parser),
    chat_template: optional(draft.template),
    embedding: draft.embedding,
  };
}

export interface AddPrefill {
  engine: string;
  modelUrl: string;
  servedName: string;
}

function startingDraft(engine: ClusterEngine | undefined, initial?: Partial<ModelDraft>): ModelDraft {
  return {
    modelUrl: '',
    servedName: '',
    memory: String(engine?.gpu_memory_percent ?? ''),
    longest: String(engine?.longest_request ?? ''),
    parser: engine?.tool_parser ?? '',
    template: '',
    embedding: false,
    ...initial,
  };
}

function Text({
  label,
  hint,
  value,
  onChange,
  required = false,
  numeric = false,
}: {
  label: string;
  hint?: string;
  value: string;
  onChange: (value: string) => void;
  required?: boolean;
  numeric?: boolean;
}) {
  return (
    <Field label={label} {...(hint === undefined ? {} : { hint })}>
      {(control) => (
        <TextInput
          {...control}
          required={required}
          inputMode={numeric ? 'numeric' : undefined}
          value={value}
          onChange={(event) => {
            onChange(event.target.value);
          }}
        />
      )}
    </Field>
  );
}

function ParserField({ value, onChange }: { value: string; onChange: (value: string) => void }) {
  return (
    <Field label="Tool calling" hint="Lets the model call tools. Pick the parser that matches the model family.">
      {(control) => (
        <Select
          {...control}
          value={value}
          options={parsers}
          onChange={(event) => {
            onChange(event.target.value);
          }}
        />
      )}
    </Field>
  );
}

function ModelFields({ draft, setDraft }: { draft: ModelDraft; setDraft: (draft: ModelDraft) => void }) {
  return (
    <>
      <Text
        label="Model folder or Hugging Face name"
        hint="Such as /data/models/qwen2.5-7b-instruct. Check it is on the tier's server on the Model files page."
        required
        value={draft.modelUrl}
        onChange={(modelUrl) => {
          setDraft({ ...draft, modelUrl });
        }}
      />
      <Text
        label="Name people see"
        hint="Shown in chat and the model lists, such as qwen2.5-7b-instruct."
        required
        value={draft.servedName}
        onChange={(servedName) => {
          setDraft({ ...draft, servedName });
        }}
      />
      <Text
        label="GPU memory share (%)"
        hint="10 to 95. Leave empty to keep the engine's current share."
        numeric
        value={draft.memory}
        onChange={(memory) => {
          setDraft({ ...draft, memory });
        }}
      />
      <ParserField
        value={draft.parser}
        onChange={(parser) => {
          setDraft({ ...draft, parser });
        }}
      />
      <label className="flex items-center gap-2 text-sm text-text md:col-span-2">
        <input
          type="checkbox"
          checked={draft.embedding}
          onChange={() => {
            setDraft({ ...draft, embedding: !draft.embedding });
          }}
        />
        Embedding model (turns text into vectors for search, not chat)
      </label>
      <details className="md:col-span-2">
        <summary className="cursor-pointer text-sm font-medium text-ink">Advanced (defaults are fine)</summary>
        <div className="mt-4 grid items-start gap-x-8 gap-y-5 md:grid-cols-2">
          <Text
            label="Longest request (tokens)"
            hint="Leave empty to use the model's own limit."
            numeric
            value={draft.longest}
            onChange={(longest) => {
              setDraft({ ...draft, longest });
            }}
          />
          <Text
            label="Chat template file (optional)"
            hint="Only when the model needs its own template for tools."
            value={draft.template}
            onChange={(template) => {
              setDraft({ ...draft, template });
            }}
          />
        </div>
      </details>
    </>
  );
}

interface FormProps {
  onReview: (action: ClusterAction) => void;
  onCancel?: () => void;
}

function Shell({
  title,
  submit,
  onSubmit,
  onCancel,
  children,
}: {
  title: string;
  submit: string;
  onSubmit: () => void;
  onCancel: (() => void) | undefined;
  children: React.ReactNode;
}) {
  return (
    <Panel title={title} actions={onCancel === undefined ? undefined : <Button onClick={onCancel}>Cancel</Button>}>
      <form
        aria-label={title}
        className="grid items-start gap-x-8 gap-y-5 md:grid-cols-2"
        onSubmit={(event: FormEvent<HTMLFormElement>) => {
          event.preventDefault();
          onSubmit();
        }}
      >
        {children}
        <div className="flex justify-end md:col-span-2">
          <Button type="submit" variant="primary">
            {submit}
          </Button>
        </div>
      </form>
    </Panel>
  );
}

export function SwitchForm({
  engine,
  initial,
  onReview,
  onCancel,
}: FormProps & { engine: ClusterEngine; initial?: Partial<ModelDraft> }) {
  const [draft, setDraft] = useState(startingDraft(engine, initial));
  return (
    <Shell
      title={`Switch the model of ${engine.name}`}
      submit="Review model switch"
      onCancel={onCancel}
      onSubmit={() => {
        onReview({ kind: 'switch_model', model: model(engine.name, draft) });
      }}
    >
      <p className="text-sm text-muted md:col-span-2">
        {`Now serving ${engine.served_name ?? 'nothing'} from ${engine.model_url ?? 'no folder'}. The next screen shows every step and who is affected before anything changes.`}
      </p>
      <ModelFields draft={draft} setDraft={setDraft} />
    </Shell>
  );
}

export function AddForm({
  tier,
  name: givenName,
  copyFrom: givenCopyFrom,
  initial,
  prefill,
  onReview,
  onCancel,
}: FormProps & {
  tier: ClusterTier;
  name?: string;
  copyFrom?: string;
  initial?: Partial<ModelDraft>;
  prefill?: AddPrefill;
}) {
  const [name, setName] = useState(givenName ?? prefill?.engine ?? '');
  const [copyFrom, setCopyFrom] = useState(givenCopyFrom ?? tier.engines[0]?.name ?? '');
  const [draft, setDraft] = useState(
    startingDraft(
      undefined,
      initial ?? (prefill === undefined ? undefined : { modelUrl: prefill.modelUrl, servedName: prefill.servedName }),
    ),
  );
  return (
    <Shell
      title={`Add an engine to the ${tier.name} tier`}
      submit="Review new engine"
      onCancel={onCancel}
      onSubmit={() => {
        onReview({
          kind: 'add_engine',
          tier: tier.name,
          copy_from: copyFrom,
          model: model(name, draft),
        });
      }}
    >
      {prefill === undefined ? null : (
        <p className="text-sm text-muted md:col-span-2">
          {`To replace a model people use now instead, cancel this and press Switch model on one of the ${tier.name} engines below; ${prefill.servedName} is filled in for you there.`}
        </p>
      )}
      <Text
        label="Engine name"
        hint={`Such as ${tier.name}-llm2. Its model volume must already exist with the same name.`}
        required
        value={name}
        onChange={setName}
      />
      <Field label="Copy server and image settings from" hint="Only engines of this tier are offered.">
        {(control) => (
          <Select
            {...control}
            value={copyFrom}
            options={tier.engines.map((each) => ({
              value: each.name,
              label: each.name,
            }))}
            onChange={(event) => {
              setCopyFrom(event.target.value);
            }}
          />
        )}
      </Field>
      <ModelFields draft={draft} setDraft={setDraft} />
    </Shell>
  );
}

export function SettingsForm({
  engine,
  onReview,
  onCancel,
}: FormProps & { engine: ClusterEngine; onCancel: () => void }) {
  const [draft, setDraft] = useState(startingDraft(engine));
  return (
    <Panel title={`Settings of ${engine.name}`} actions={<Button onClick={onCancel}>Cancel</Button>}>
      <div className="flex flex-col gap-8">
        <form
          aria-label="Memory settings"
          className="grid items-start gap-x-8 gap-y-5 md:grid-cols-2"
          onSubmit={(event) => {
            event.preventDefault();
            onReview({
              kind: 'tune_engine',
              engine: engine.name,
              gpu_memory_percent: number(draft.memory),
              longest_request: number(draft.longest),
            });
          }}
        >
          <Text
            label="GPU memory share (%)"
            hint="10 to 95."
            numeric
            value={draft.memory}
            onChange={(memory) => {
              setDraft({ ...draft, memory });
            }}
          />
          <Text
            label="Longest request (tokens)"
            numeric
            value={draft.longest}
            onChange={(longest) => {
              setDraft({ ...draft, longest });
            }}
          />
          <div className="flex justify-end md:col-span-2">
            <Button type="submit">Review memory settings</Button>
          </div>
        </form>
        <form
          aria-label="Tool calling"
          className="grid items-start gap-x-8 gap-y-5 md:grid-cols-2"
          onSubmit={(event) => {
            event.preventDefault();
            onReview({
              kind: 'set_tool_calling',
              engine: engine.name,
              parser: optional(draft.parser),
              chat_template: optional(draft.template),
            });
          }}
        >
          <ParserField
            value={draft.parser}
            onChange={(parser) => {
              setDraft({ ...draft, parser });
            }}
          />
          <Text
            label="Chat template file (optional)"
            value={draft.template}
            onChange={(template) => {
              setDraft({ ...draft, template });
            }}
          />
          <div className="flex justify-end md:col-span-2">
            <Button type="submit">Review tool calling</Button>
          </div>
        </form>
      </div>
    </Panel>
  );
}
