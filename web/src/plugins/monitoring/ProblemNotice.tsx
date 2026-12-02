function asSentence(problem: string) {
  const capitalised = problem.charAt(0).toUpperCase() + problem.slice(1);
  return capitalised.endsWith(".") ? capitalised : `${capitalised}.`;
}

export function ProblemNotice({ problem }: { problem: string | null }) {
  if (problem === null) {
    return null;
  }
  return (
    <p role="status" className="rounded-box bg-warn-bg px-3 py-2 text-sm text-warn">
      <strong className="font-semibold">No data. </strong>
      {asSentence(problem)}
    </p>
  );
}
