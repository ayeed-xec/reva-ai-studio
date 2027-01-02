import { Field, Select, TextInput } from '../../ui/Field';
import type { Manifest, Rung, Runtime } from './api';
import { rungLabels, runtimeLabels } from './labels';

export const defaultManifest: Manifest = {
  rung: 'class_model',
  runtime: 'browser',
  memory_mb: null,
  input_tokens: 512,
  output_tokens: 128,
};

const defaultServerMemory = 1024;

const rungOptions = (Object.keys(rungLabels) as Rung[]).map((rung) => ({ value: rung, label: rungLabels[rung] }));
const runtimeOptions = (Object.keys(runtimeLabels) as Runtime[]).map((runtime) => ({
  value: runtime,
  label: runtimeLabels[runtime],
}));

function withRuntime(manifest: Manifest, runtime: Runtime): Manifest {
  return {
    ...manifest,
    runtime,
    memory_mb: runtime === 'browser' ? null : (manifest.memory_mb ?? defaultServerMemory),
  };
}

function withRung(manifest: Manifest, rung: Rung): Manifest {
  const changed = { ...manifest, rung };
  return rung === 'training_slice' ? withRuntime(changed, 'server') : changed;
}

interface ManifestFieldsProps {
  value: Manifest;
  onChange?: (manifest: Manifest) => void;
}

export function ManifestFields({ value, onChange }: ManifestFieldsProps) {
  const disabled = onChange === undefined;

  function number(field: 'memory_mb' | 'input_tokens' | 'output_tokens', text: string) {
    onChange?.({ ...value, [field]: Number.parseInt(text, 10) || 0 });
  }

  return (
    <div className="grid gap-x-6 gap-y-5 sm:grid-cols-2">
      <Field label="What does this lab need?" hint="Students never pick a GPU. The studio reserves what the lab needs.">
        {(control) => (
          <Select
            {...control}
            disabled={disabled}
            options={rungOptions}
            value={value.rung}
            onChange={(event) => {
              onChange?.(withRung(value, event.target.value as Rung));
            }}
          />
        )}
      </Field>
      <Field
        label="Where does the notebook run?"
        hint={
          value.rung === 'training_slice'
            ? 'Training together needs a REVA server.'
            : 'Notebooks in the browser cannot load PyTorch or Transformers.'
        }
      >
        {(control) => (
          <Select
            {...control}
            disabled={disabled || value.rung === 'training_slice'}
            options={runtimeOptions}
            value={value.runtime}
            onChange={(event) => {
              onChange?.(withRuntime(value, event.target.value as Runtime));
            }}
          />
        )}
      </Field>
      <details className="sm:col-span-2">
        <summary className="cursor-pointer text-sm font-medium text-ink">Advanced: memory and answer length</summary>
        <div className="mt-4 grid gap-x-6 gap-y-5 sm:grid-cols-2">
      {value.memory_mb === null ? null : (
        <Field label="Notebook memory (MB)" hint="Leave as is unless a lab runs out of memory. 256 to 16,384 MB; 1,024 suits most labs.">
          {(control) => (
            <TextInput
              {...control}
              type="number"
              min={256}
              max={16384}
              disabled={disabled}
              value={value.memory_mb ?? ''}
              onChange={(event) => {
                number('memory_mb', event.target.value);
              }}
            />
          )}
        </Field>
      )}
      <Field label="Input tokens per model call" hint="Leave as is unless students paste long documents. 512 for most labs; 2,048 for retrieval labs.">
        {(control) => (
          <TextInput
            {...control}
            type="number"
            min={1}
            max={8192}
            disabled={disabled}
            value={value.input_tokens}
            onChange={(event) => {
              number('input_tokens', event.target.value);
            }}
          />
        )}
      </Field>
      <Field label="Output tokens per model call" hint="Leave as is unless answers get cut off. 128 keeps a class of 60 within its time budget.">
        {(control) => (
          <TextInput
            {...control}
            type="number"
            min={1}
            max={8192}
            disabled={disabled}
            value={value.output_tokens}
            onChange={(event) => {
              number('output_tokens', event.target.value);
            }}
          />
        )}
      </Field>
        </div>
      </details>
    </div>
  );
}
