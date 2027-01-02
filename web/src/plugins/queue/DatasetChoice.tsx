import { useQuery } from '@tanstack/react-query';
import { Button } from '../../ui/Button';
import { Field, Select, TextInput } from '../../ui/Field';
import { datasetChoicesQuery } from './api';

const MAX_DATASETS = 8;

export function slugsIn(text: string): string[] {
  return [...new Set(text.split(/[\s,]+/).filter((slug) => slug !== ''))];
}

export function DatasetChoice({ value, onChange }: { value: string; onChange: (value: string) => void }) {
  const choices = useQuery(datasetChoicesQuery);
  const usable = (choices.data ?? []).filter((dataset) => !dataset.hidden && dataset.version !== null);
  const chosen = slugsIn(value);
  const where = 'The job reads each one at /datasets/<name>/.';
  if (usable.length === 0) {
    return (
      <Field label="Datasets (optional)" hint={`Short names from the Datasets page, separated by commas. ${where}`}>
        {(control) => (
          <TextInput
            {...control}
            value={value}
            onChange={(event) => {
              onChange(event.target.value);
            }}
          />
        )}
      </Field>
    );
  }
  const left = usable.filter((dataset) => !chosen.includes(dataset.slug));
  const full = chosen.length >= MAX_DATASETS;
  return (
    <div className="flex flex-col gap-3">
      <Field label="Datasets (optional)" hint={`Up to ${String(MAX_DATASETS)}. ${where}`}>
        {(control) => (
          <Select
            {...control}
            value=""
            disabled={full || left.length === 0}
            options={[
              { value: '', label: left.length === 0 ? 'All your datasets are added' : 'Add a dataset' },
              ...left.map((dataset) => ({ value: dataset.slug, label: dataset.name })),
            ]}
            onChange={(event) => {
              onChange([...chosen, event.target.value].join(', '));
            }}
          />
        )}
      </Field>
      {chosen.length === 0 ? null : (
        <ul aria-label="Datasets for this job" className="flex flex-col gap-2">
          {chosen.map((slug) => (
            <li key={slug} className="flex items-center justify-between gap-3 text-sm">
              <code className="min-w-0 font-mono break-all text-text">{`/datasets/${slug}/`}</code>
              <Button
                variant="ghost"
                size="sm"
                aria-label={`Remove ${slug}`}
                onClick={() => {
                  onChange(chosen.filter((other) => other !== slug).join(', '));
                }}
              >
                Remove
              </Button>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
