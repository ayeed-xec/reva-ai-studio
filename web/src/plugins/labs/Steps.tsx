const labels = ['Create the lab', 'Add the teaching team', 'Publish to a batch'];

export function Steps({ current }: { current: 1 | 2 | 3 | 4 }) {
  return (
    <ol aria-label="Steps" className="flex flex-wrap gap-2 text-sm">
      {labels.map((label, index) => {
        const number = index + 1;
        const state = number < current ? 'done' : number === current ? 'current' : 'later';
        return (
          <li
            key={label}
            {...(state === 'current' ? { 'aria-current': 'step' as const } : {})}
            className={`rounded-pill border px-3 py-1 ${
              state === 'current'
                ? 'border-action bg-action font-semibold text-bg'
                : state === 'done'
                  ? 'border-line-strong text-ink'
                  : 'border-line text-muted'
            }`}
          >
            {`Step ${String(number)}: ${label}`}
            {state === 'done' ? ' (done)' : ''}
          </li>
        );
      })}
    </ol>
  );
}
