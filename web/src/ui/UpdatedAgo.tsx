import { useEffect, useState } from "react";

export function UpdatedAgo({ at }: { at: number }) {
  const [now, setNow] = useState(() => Date.now());
  useEffect(() => {
    const timer = window.setInterval(() => {
      setNow(Date.now());
    }, 1000);
    return () => {
      window.clearInterval(timer);
    };
  }, []);
  if (at === 0) {
    return null;
  }
  const seconds = Math.max(0, Math.round((now - at) / 1000));
  return (
    <p role="status" className="text-xs text-muted">
      {`Updated ${String(seconds)}s ago`}
    </p>
  );
}
