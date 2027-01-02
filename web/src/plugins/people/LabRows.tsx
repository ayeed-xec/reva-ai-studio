import { LabCover } from '../../ui/LabCover';
import type { BatchLab } from './labsOfBatches';

interface LabRowsProps {
  label: string;
  labs: readonly BatchLab[];
  lines: (lab: BatchLab) => readonly string[];
}

export function LabRows({ label, labs, lines }: LabRowsProps) {
  return (
    <ul aria-label={label} className="grid gap-x-8 gap-y-4 sm:grid-cols-2 xl:grid-cols-3">
      {labs.map((lab) => (
        <li key={`${lab.lab}-${lab.dueAt}`} className="grid grid-cols-[5.5rem_minmax(0,1fr)] items-center gap-4">
          <div className="aspect-[3/2] overflow-hidden rounded-box">
            <LabCover lab={lab.lab} title={lab.title} />
          </div>
          <div className="flex min-w-0 flex-col gap-0.5">
            <span className="text-base font-medium text-ink">{lab.title}</span>
            {lines(lab).map((line) => (
              <span key={line} className="text-sm text-muted">
                {line}
              </span>
            ))}
          </div>
        </li>
      ))}
    </ul>
  );
}
