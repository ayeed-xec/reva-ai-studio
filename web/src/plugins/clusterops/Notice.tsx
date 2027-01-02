import type { ReactNode } from 'react';

const tones = {
  info: 'bg-info-bg text-info',
  warn: 'bg-warn-bg text-warn',
  err: 'bg-err-bg text-err',
} as const;

interface NoticeProps {
  tone: keyof typeof tones;
  role?: 'note' | 'alert' | 'status';
  label?: string;
  children: ReactNode;
}

export function Notice({ tone, role, label, children }: NoticeProps) {
  return (
    <div role={role} aria-label={label} className={`rounded-box px-4 py-3 text-sm ${tones[tone]}`}>
      {children}
    </div>
  );
}
