import { useQuery } from '@tanstack/react-query';
import { useState } from 'react';
import { useParams, useSearchParams } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { EmptyState } from '../../ui/states';
import { comparisonQuery, type NotebookCellChange, type NotebookDiffLine, type NotebookVersionComparison } from './api';
import { noteText, savedAt } from './versionLabels';

const changeWords: Record<NotebookCellChange['change'], string> = {
  same: 'Unchanged',
  changed: 'Changed',
  added: 'Added',
  removed: 'Removed',
};

const lineLooks: Record<NotebookDiffLine['change'], { mark: string; words: string; look: string }> = {
  same: { mark: ' ', words: '', look: 'text-text' },
  added: { mark: '+', words: 'Added: ', look: 'bg-ok-bg text-ok' },
  removed: { mark: '-', words: 'Removed: ', look: 'bg-err-bg text-err' },
};

function cellName(cell: NotebookCellChange) {
  if (cell.before !== null && cell.after !== null && cell.before !== cell.after) {
    return `Cell ${String(cell.before)} (now cell ${String(cell.after)})`;
  }
  return `Cell ${String(cell.after ?? cell.before ?? 0)}`;
}

function Lines({ label, lines }: { label: string; lines: readonly NotebookDiffLine[] }) {
  if (lines.length === 0) {
    return null;
  }
  return (
    <div className="flex flex-col gap-1">
      <h4 className="text-xs font-medium text-muted">{label}</h4>
      <pre className="overflow-x-auto font-mono text-xs">
        {lines.map((line, index) => (
          <div key={index} className={`whitespace-pre-wrap ${lineLooks[line.change].look}`}>
            <span aria-hidden="true">{`${lineLooks[line.change].mark} `}</span>
            {lineLooks[line.change].words === '' ? null : (
              <span className="sr-only">{lineLooks[line.change].words}</span>
            )}
            {line.text === '' ? ' ' : line.text}
          </div>
        ))}
      </pre>
    </div>
  );
}

export function summary(cells: readonly NotebookCellChange[]) {
  const count = (change: NotebookCellChange['change']) => cells.filter((cell) => cell.change === change).length;
  return `${String(count('changed'))} changed, ${String(count('added'))} added, ${String(count('removed'))} removed, ${String(count('same'))} unchanged`;
}

function Comparison({ lab, comparison }: { lab: string; comparison: NotebookVersionComparison }) {
  const [showSame, setShowSame] = useState(false);
  const shown = comparison.cells.filter((cell) => showSame || cell.change !== 'same');
  return (
    <div className="flex flex-col gap-4">
      <PageHead
        title={`Compare versions of ${comparison.lab_title}`}
        subtitle={`Older: ${savedAt(comparison.older)} (${noteText(comparison.older)}). Newer: ${savedAt(comparison.newer)} (${noteText(comparison.newer)}).`}
        actions={<ButtonLink to={`/notebooks/${lab}`}>Back to my notebook</ButtonLink>}
      />
      <div className="flex flex-wrap items-center justify-between gap-2">
        <p className="text-sm text-text">{summary(comparison.cells)}</p>
        <label className="flex items-center gap-2 text-sm text-text">
          <input
            type="checkbox"
            checked={showSame}
            onChange={() => {
              setShowSame((now) => !now);
            }}
          />
          Show unchanged cells
        </label>
      </div>
      {shown.length === 0 ? (
        <EmptyState title="No differences" detail="These two versions have the same cells and the same outputs." />
      ) : (
        <ol className="flex flex-col gap-3" aria-label="Cells">
          {shown.map((cell, index) => (
            <li key={index} className="flex flex-col gap-2 rounded-box border border-line bg-bg p-3">
              <h3 className="text-sm font-semibold text-ink">{`${cellName(cell)}: ${changeWords[cell.change]}`}</h3>
              <Lines label="Code or text" lines={cell.source} />
              <Lines label="Output" lines={cell.outputs} />
            </li>
          ))}
        </ol>
      )}
    </div>
  );
}

export default function ComparePage() {
  const { labId = '' } = useParams();
  const [search] = useSearchParams();
  const older = search.get('older') ?? '';
  const newer = search.get('newer') ?? '';
  const comparison = useQuery({ ...comparisonQuery(labId, older, newer), enabled: older !== '' && newer !== '' });
  if (older === '' || newer === '') {
    return (
      <EmptyState
        title="Pick two versions to compare"
        detail="Go back to your notebook, tick two versions in the list and press Compare the two picked versions."
        action={<ButtonLink to={`/notebooks/${labId}`}>Back to my notebook</ButtonLink>}
      />
    );
  }
  return (
    <QueryStatus query={comparison} loading="Comparing the two versions" failure="The versions could not be compared">
      {(found) => <Comparison lab={labId} comparison={found} />}
    </QueryStatus>
  );
}
