import type { NotebookCell } from './api';

const kindNames: Record<NotebookCell['kind'], string> = {
  code: 'Code',
  markdown: 'Text',
  raw: 'Raw',
};

function CellOutput({ output }: { output: NotebookCell['outputs'][number] }) {
  if (output.kind === 'image' && output.data !== null && output.media_type !== null) {
    return (
      <img
        className="max-w-full rounded-box border border-line"
        alt="A chart or figure the cell made"
        src={`data:${output.media_type};base64,${output.data}`}
      />
    );
  }
  const tone =
    output.kind === 'error' ? 'text-err' : output.kind === 'other' ? 'text-muted italic' : 'text-text';
  return <pre className={`overflow-x-auto font-mono text-xs whitespace-pre-wrap ${tone}`}>{output.text}</pre>;
}

export function NotebookCells({ cells }: { cells: readonly NotebookCell[] }) {
  if (cells.length === 0) {
    return <p className="text-sm text-muted">This version has no cells.</p>;
  }
  return (
    <ol className="flex flex-col gap-3" aria-label="Cells">
      {cells.map((cell, index) => (
        <li key={index} className="rounded-box border border-line bg-bg">
          <div className="flex items-center gap-2 border-b border-line bg-side px-3 py-1.5 text-xs text-muted">
            <span className="font-medium">{`Cell ${String(index + 1)}`}</span>
            <span>{kindNames[cell.kind]}</span>
            {cell.execution_count === null ? null : <span>{`Run ${String(cell.execution_count)}`}</span>}
          </div>
          <pre
            className={`overflow-x-auto px-3 py-2 text-sm whitespace-pre-wrap text-ink ${cell.kind === 'code' ? 'font-mono' : ''}`}
          >
            {cell.source === '' ? ' ' : cell.source}
          </pre>
          {cell.outputs.length === 0 ? null : (
            <div className="flex flex-col gap-2 border-t border-line px-3 py-2" aria-label={`Output of cell ${String(index + 1)}`}>
              {cell.outputs.map((output, place) => (
                <CellOutput key={place} output={output} />
              ))}
            </div>
          )}
        </li>
      ))}
    </ol>
  );
}
