import type { Machine } from './kernel';

export function Cells({ gpu, busy }: { gpu: boolean; busy: boolean }) {
  const across = gpu ? 4 : 2;
  return (
    <span aria-hidden="true" className={`cells grid shrink-0 ${gpu ? 'grid-cols-4 gap-[1.5px] text-brand' : 'grid-cols-2 gap-[2px] text-info'}`}>
      {Array.from({ length: across * across }, (_, place) => (
        <span
          key={place}
          className={`bg-current ${gpu ? 'size-[3.5px] rounded-[1px]' : 'size-[8px] rounded-[2.5px]'} ${busy ? 'motion-safe:animate-cell' : 'opacity-70'}`}
        />
      ))}
    </span>
  );
}

export function ComputeChip({ machine, busy }: { machine: Machine | null; busy: boolean }) {
  if (machine === null) {
    return null;
  }
  const { gpu, memory } = machine;
  return (
    <span
      title={`${gpu ? 'GPU' : 'CPU'}, ${String(memory)} MB of memory in use`}
      className="hidden h-9 items-center gap-2.5 rounded-pill bg-side pr-4 pl-3 text-sm whitespace-nowrap tabular-nums sm:flex"
    >
      <Cells gpu={gpu} busy={busy} />
      <span className="font-medium text-ink">{gpu ? 'GPU' : 'CPU'}</span>
      <span className="hidden text-muted md:inline">{`${String(memory)} MB`}</span>
    </span>
  );
}
