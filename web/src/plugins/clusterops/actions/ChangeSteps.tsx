const steps = ['Review what changes', 'Give a reason and confirm', 'See the result'];

export function ChangeSteps({ current }: { current: number }) {
  return (
    <ol aria-label="Steps" className="flex flex-wrap gap-3 text-xs">
      {steps.map((step, index) => {
        const number = index + 1;
        const state = number < current ? 'done' : number === current ? 'current' : 'next';
        return (
          <li
            key={step}
            aria-current={state === 'current' ? 'step' : undefined}
            className={state === 'current' ? 'font-semibold text-ink' : 'text-muted'}
          >
            {`${String(number)}. ${step}`}
            {state === 'done' ? ' (done)' : ''}
          </li>
        );
      })}
    </ol>
  );
}
