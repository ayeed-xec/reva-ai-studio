import { useMutation, useQuery } from '@tanstack/react-query';
import { Button } from '../../ui/Button';
import { Field, Select, TextInput } from '../../ui/Field';
import { Segmented } from '../../ui/Segmented';
import { useToasts } from '../../ui/toasts';
import {
  batchesQuery,
  dayOffset,
  exportUsage,
  roleLabels,
  roles,
  sourceLabels,
  sources,
  type Bucket,
  type UsageFilters,
  type UsageSource,
} from './usageApi';

export type RangeChoice = '7' | '30' | '90' | 'custom';

export interface FilterState {
  range: RangeChoice;
  from: string;
  to: string;
  bucket: Bucket;
  source: UsageSource | '';
  role: string;
  batch: string;
}

export function startingFilters(): FilterState {
  return { range: '30', from: dayOffset(-29), to: dayOffset(0), bucket: 'day', source: '', role: '', batch: '' };
}

export function filtersOf(state: FilterState): UsageFilters {
  const days = Number(state.range);
  const custom = state.range === 'custom';
  return {
    from: custom ? state.from : dayOffset(1 - days),
    to: custom ? state.to : dayOffset(0),
    bucket: state.bucket,
    ...(state.source === '' ? {} : { source: state.source }),
    ...(state.role === '' ? {} : { role: state.role }),
    ...(state.batch === '' ? {} : { batch: state.batch }),
  };
}

const ranges: readonly { value: RangeChoice; label: string }[] = [
  { value: '7', label: '7 days' },
  { value: '30', label: '30 days' },
  { value: '90', label: '90 days' },
  { value: 'custom', label: 'Custom' },
];

const buckets: readonly { value: Bucket; label: string }[] = [
  { value: 'day', label: 'By day' },
  { value: 'week', label: 'By week' },
  { value: 'month', label: 'By month' },
];

function saveFile(document: string, name: string) {
  const address = URL.createObjectURL(new Blob([document], { type: 'text/csv' }));
  const link = window.document.createElement('a');
  link.href = address;
  link.download = name;
  link.click();
  URL.revokeObjectURL(address);
}

export function ExportUsage({ filters }: { filters: UsageFilters }) {
  const show = useToasts((state) => state.show);
  const name = `token-usage-${filters.from ?? 'start'}-to-${filters.to ?? 'today'}.csv`;
  const exporting = useMutation({
    mutationFn: () => exportUsage(filters),
    onSuccess: (document) => {
      saveFile(document, name);
      show(`Saved ${name} with one row per person, day, source and model.`, 'ok');
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });
  return (
    <Button
      variant="primary"
      disabled={exporting.isPending}
      onClick={() => {
        exporting.mutate();
      }}
    >
      {exporting.isPending ? 'Exporting' : 'Export CSV'}
    </Button>
  );
}

function BatchFilter({ value, onChange }: { value: string; onChange: (batch: string) => void }) {
  const batches = useQuery(batchesQuery);
  return (
    <Field label="Batch">
      {(control) => (
        <Select
          {...control}
          value={value}
          options={[
            { value: '', label: 'All batches' },
            ...(batches.data ?? []).map((batch) => ({ value: batch.id, label: batch.name })),
          ]}
          onChange={(event) => {
            onChange(event.target.value);
          }}
        />
      )}
    </Field>
  );
}

interface FiltersBarProps {
  state: FilterState;
  onChange: (state: FilterState) => void;
  everyone: boolean;
}

export function UsageFiltersBar({ state, onChange, everyone }: FiltersBarProps) {
  return (
    <div className="flex flex-col gap-3 rounded-box border border-line bg-side p-3">
      <div className="flex flex-wrap items-center gap-3">
        <Segmented
          label="Date range"
          options={ranges}
          value={state.range}
          onChange={(range) => {
            onChange({ ...state, range });
          }}
        />
        <Segmented
          label="Group the chart"
          options={buckets}
          value={state.bucket}
          onChange={(bucket) => {
            onChange({ ...state, bucket });
          }}
        />
      </div>
      <div className="grid grid-cols-[repeat(auto-fit,minmax(160px,1fr))] gap-3">
        {state.range === 'custom' ? (
          <>
            <Field label="From">
              {(control) => (
                <TextInput
                  {...control}
                  type="date"
                  value={state.from}
                  max={state.to}
                  onChange={(event) => {
                    onChange({ ...state, from: event.target.value });
                  }}
                />
              )}
            </Field>
            <Field label="To">
              {(control) => (
                <TextInput
                  {...control}
                  type="date"
                  value={state.to}
                  min={state.from}
                  onChange={(event) => {
                    onChange({ ...state, to: event.target.value });
                  }}
                />
              )}
            </Field>
          </>
        ) : null}
        <Field label="Source">
          {(control) => (
            <Select
              {...control}
              value={state.source}
              options={[
                { value: '', label: 'Every source' },
                ...sources.map((source) => ({ value: source, label: sourceLabels[source] })),
              ]}
              onChange={(event) => {
                onChange({ ...state, source: event.target.value as UsageSource | '' });
              }}
            />
          )}
        </Field>
        {everyone ? (
          <>
            <Field label="Role">
              {(control) => (
                <Select
                  {...control}
                  value={state.role}
                  options={[
                    { value: '', label: 'Every role' },
                    ...roles.map((role) => ({ value: role, label: roleLabels[role] ?? role })),
                  ]}
                  onChange={(event) => {
                    onChange({ ...state, role: event.target.value });
                  }}
                />
              )}
            </Field>
            <BatchFilter
              value={state.batch}
              onChange={(batch) => {
                onChange({ ...state, batch });
              }}
            />
          </>
        ) : null}
      </div>
    </div>
  );
}
