import { useMutation, useQueryClient } from '@tanstack/react-query';
import { Button } from '../../../ui/Button';
import { Pill } from '../../../ui/Pill';
import { finishStep, runbooksQuery, type ClusterRun } from '../api';

export function RunCard({ run }: { run: ClusterRun }) {
  const queryClient = useQueryClient();
  const step = useMutation({
    mutationFn: () => finishStep(run.id),
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: runbooksQuery.queryKey });
    },
  });
  const finished = run.next_step === null;
  return (
    <li aria-label={`${run.title}: ${run.subject}`} className="flex flex-col gap-2 rounded-box border border-line p-3 text-sm">
      <span className="flex flex-wrap items-center gap-2">
        <span className="font-semibold text-ink">{run.title}</span>
        <span>{run.subject}</span>
        {finished ? (
          <Pill tone="ok">Finished</Pill>
        ) : (
          <Pill tone="info">{`Step ${String(run.steps_done + 1)} of ${String(run.step_count)}`}</Pill>
        )}
      </span>
      <span className="text-muted">
        {`Started by ${run.started_by.display_name ?? 'unknown'}: ${run.reason}. Last step marked by ${run.last_by.display_name ?? 'unknown'}.`}
      </span>
      {run.next_step === null ? null : (
        <span className="flex flex-wrap items-center justify-between gap-2">
          <span className="text-ink">{`Next: ${run.next_step}`}</span>
          <Button
            variant="primary"
            disabled={step.isPending}
            onClick={() => {
              step.mutate();
            }}
          >
            Mark this step done
          </Button>
        </span>
      )}
      {step.error === null ? null : (
        <span role="alert" className="font-medium text-err">
          {step.error.message}
        </span>
      )}
    </li>
  );
}
