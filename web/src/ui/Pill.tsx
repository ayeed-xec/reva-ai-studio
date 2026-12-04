export type PillTone = 'neutral' | 'ok' | 'warn' | 'err' | 'info';

const tones: Record<PillTone, string> = {
  neutral: 'bg-hover text-text',
  ok: 'bg-ok-bg text-ok',
  warn: 'bg-warn-bg text-warn',
  err: 'bg-err-bg text-err',
  info: 'bg-info-bg text-info',
};

interface PillProps {
  tone?: PillTone | undefined;
  children: string;
}

export function Pill({ tone = 'neutral', children }: PillProps) {
  return (
    <span
      className={`inline-flex h-5 items-center whitespace-nowrap rounded-pill px-2 text-xs font-semibold ${tones[tone]}`}
    >
      {children}
    </span>
  );
}
