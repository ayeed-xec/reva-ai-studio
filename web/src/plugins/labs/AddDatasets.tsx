import { useMutation } from '@tanstack/react-query';
import { Button } from '../../ui/Button';
import { Pill } from '../../ui/Pill';
import type { LibraryDatasetResult } from './libraryApi';

const outcomes = {
  added: { tone: 'ok', label: 'Added' },
  present: { tone: 'neutral', label: 'Already there' },
  failed: { tone: 'err', label: 'Not added' },
} as const;

export function AddDatasets({
  label,
  pending,
  add,
}: {
  label: string;
  pending: string;
  add: () => Promise<{ datasets: LibraryDatasetResult[] }>;
}) {
  const adding = useMutation({ mutationFn: add });
  return (
    <div className="flex flex-col gap-3">
      <div>
        <Button
          disabled={adding.isPending}
          onClick={() => {
            adding.mutate();
          }}
        >
          {adding.isPending ? pending : label}
        </Button>
      </div>
      {adding.error === null ? null : (
        <p role="alert" className="text-sm text-err">
          {adding.error.message}
        </p>
      )}
      {adding.data === undefined ? null : adding.data.datasets.length === 0 ? (
        <p role="status" className="text-sm text-muted">
          No lab declares a dataset, so nothing was added.
        </p>
      ) : (
        <ul role="status" aria-label="Datasets" className="flex flex-col gap-2 text-sm text-text">
          {adding.data.datasets.map((result) => (
            <li key={`${result.lab}-${result.slug}`} className="flex flex-col gap-1">
              <span className="flex flex-wrap items-center gap-2">
                <Pill tone={outcomes[result.outcome].tone}>{outcomes[result.outcome].label}</Pill>
                <span>{result.message}</span>
              </span>
              <span className="text-muted">{`Licence: ${result.licence}`}</span>
            </li>
          ))}
        </ul>
      )}
    </div>
  );
}
