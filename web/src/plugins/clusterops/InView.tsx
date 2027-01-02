import { useEffect, useRef, type ReactNode } from 'react';

export function InView({ children }: { children: ReactNode }) {
  const box = useRef<HTMLDivElement>(null);
  useEffect(() => {
    box.current?.focus();
  }, []);
  return (
    <div ref={box} tabIndex={-1} className="scroll-mt-6 outline-none">
      {children}
    </div>
  );
}
