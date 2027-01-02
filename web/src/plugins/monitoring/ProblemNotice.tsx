import type { ReactNode } from "react";

function asSentence(problem: string) {
  const capitalised = problem.charAt(0).toUpperCase() + problem.slice(1);
  return capitalised.endsWith(".") ? capitalised : `${capitalised}.`;
}

export function ProblemNotice({ problem }: { problem: string | null }) {
  if (problem === null) {
    return null;
  }
  return (
    <p role="status" className="rounded-box bg-warn-bg px-4 py-3 text-sm text-warn">
      <strong className="font-semibold">No data. </strong>
      {asSentence(problem)}
    </p>
  );
}

export function Padded({ children }: { children: ReactNode }) {
  return <div className="px-6 empty:hidden">{children}</div>;
}
