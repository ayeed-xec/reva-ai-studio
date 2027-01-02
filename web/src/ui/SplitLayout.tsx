import type { ReactNode } from 'react';

interface SplitLayoutProps {
  aside: ReactNode;
  children: ReactNode;
}

export function SplitLayout({ aside, children }: SplitLayoutProps) {
  return (
    <div className="grid items-start gap-8 lg:grid-cols-[minmax(0,1fr)_20rem]">
      <div className="flex min-w-0 flex-col gap-8">{children}</div>
      <aside className="flex min-w-0 flex-col gap-4 rounded-lg bg-side p-6 lg:sticky lg:top-6">{aside}</aside>
    </div>
  );
}
