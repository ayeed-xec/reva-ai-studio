import { Icon } from '../../ui/Icon';

export type LabStep = 'content' | 'test' | 'publish' | 'team';

export interface StepState {
  id: LabStep;
  label: string;
  detail: string;
  done: boolean;
}

interface StepsProps {
  steps: readonly StepState[];
  current: LabStep;
  next: LabStep | null;
  onChoose: (step: LabStep) => void;
}

export function Steps({ steps, current, next, onChoose }: StepsProps) {
  return (
    <nav aria-label="Lab steps">
      <ol aria-label="Steps" className="grid grid-cols-2 gap-1 rounded-lg bg-side p-1.5 lg:grid-cols-4">
        {steps.map((step, index) => (
          <li key={step.id} className="min-w-0">
            <button
              type="button"
              {...(step.id === current ? { 'aria-current': 'step' as const } : {})}
              onClick={() => {
                onChoose(step.id);
              }}
              className="flex size-full items-start gap-3 rounded-box px-3.5 py-3 text-left hover:bg-hover aria-[current=step]:bg-bg aria-[current=step]:shadow-card"
            >
              <span
                aria-hidden="true"
                className={`flex size-6 shrink-0 items-center justify-center rounded-pill text-xs font-medium ${
                  step.done ? 'bg-ok-bg text-ok' : step.id === next ? 'bg-ink text-bg' : 'bg-hover text-text'
                }`}
              >
                {step.done ? <Icon name="check" size={12} /> : index + 1}
              </span>
              <span className="flex min-w-0 flex-col gap-0.5">
                <span className="text-base font-medium text-ink">
                  {step.label}
                  {step.done ? <span className="sr-only">{' (done)'}</span> : null}{' '}
                </span>
                <span className="text-sm text-muted">{step.id === next ? `Next: ${step.detail}` : step.detail}</span>
              </span>
            </button>
          </li>
        ))}
      </ol>
    </nav>
  );
}
