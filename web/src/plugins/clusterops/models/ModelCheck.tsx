import { Pill } from '../../../ui/Pill';
import { gigabytes, type ClusterModelCheck } from '../api';

function billions(parameters: number) {
  const value = parameters / 1_000_000_000;
  return value >= 1 ? `${value.toFixed(1)} billion` : `${String(Math.round(parameters / 1_000_000))} million`;
}

export function CheckPills({ check }: { check: ClusterModelCheck | null }) {
  if (check === null) {
    return <span className="text-muted">Not checked</span>;
  }
  return (
    <span className="flex flex-wrap gap-1">
      {check.ready ? <Pill tone="ok">Can be served</Pill> : <Pill tone="err">Cannot be served</Pill>}
      {check.embedding ? <Pill tone="info">Embedding</Pill> : null}
      {check.warnings.length > 0 ? <Pill tone="warn">{`${String(check.warnings.length)} to check`}</Pill> : null}
    </span>
  );
}

export function ModelCheckSummary({ check, gpuGib }: { check: ClusterModelCheck; gpuGib: number }) {
  const facts = [
    check.architecture === null ? null : `Architecture ${check.architecture}`,
    check.parameters === null ? null : `about ${billions(check.parameters)} parameters`,
    check.dtype === null ? null : `stored as ${check.dtype}`,
    `${gigabytes(check.size_bytes)} of files`,
    `needs about ${gigabytes(check.needs_gpu_bytes)} of GPU memory (each GPU has ${String(gpuGib)} GB)`,
  ].filter((fact) => fact !== null);
  return (
    <section aria-label="Model check" className="flex flex-col gap-3 rounded-lg bg-bg px-6 py-5 text-sm text-text shadow-cell">
      <CheckPills check={check} />
      <p>{facts.join(', ')}.</p>
      {check.problems.length === 0 ? null : (
        <ul aria-label="What must be fixed" className="list-disc pl-5 text-err">
          {check.problems.map((problem) => (
            <li key={problem}>{problem}</li>
          ))}
        </ul>
      )}
      {check.warnings.length === 0 ? null : (
        <ul aria-label="What to check" className="list-disc pl-5 text-warn">
          {check.warnings.map((warning) => (
            <li key={warning}>{warning}</li>
          ))}
        </ul>
      )}
      {check.embedding ? (
        <p className="text-muted">
          This is an embedding model: it turns text into vectors for search and is marked as such when it is served.
        </p>
      ) : null}
    </section>
  );
}
