const RADIUS = 8;
const AROUND = 2 * Math.PI * RADIUS;

export function Ring({ part, size = 20 }: { part: number; size?: number }) {
  const shown = Math.min(Math.max(part, 0), 1);
  return (
    <svg viewBox="0 0 20 20" width={size} height={size} aria-hidden="true" className="shrink-0 -rotate-90">
      <circle cx="10" cy="10" r={RADIUS} fill="none" strokeWidth="2.5" className="stroke-line-strong" />
      <circle
        cx="10"
        cy="10"
        r={RADIUS}
        fill="none"
        strokeWidth="2.5"
        strokeLinecap="round"
        strokeDasharray={`${String(AROUND * shown)} ${String(AROUND)}`}
        className={`motion-safe:transition-[stroke-dasharray] motion-safe:duration-500 ${shown === 0 ? 'stroke-line-strong' : shown === 1 ? 'stroke-ok' : 'stroke-brand'}`}
      />
    </svg>
  );
}
