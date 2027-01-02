import { useMutation, useQueryClient } from '@tanstack/react-query';
import { Button } from '../../../ui/Button';
import { Pill } from '../../../ui/Pill';
import { Row } from '../Rows';
import { finishStep, runbooksQuery, type ClusterRun } from '../api';

export function RunCard({ run, first }: { run: ClusterRun; first: boolean }) {
  const queryClient = useQueryClient();
  const step = useMutation({
    mutationFn: () => finishStep(run.id),
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: runbooksQuery.queryKey });
    },
  });
  const { next_step: next } = run;
  return (
    <Row
      label={`${run.title}: ${run.subject}`}
      title={
        <>
          {run.title} <span className="font-normal text-muted">for {run.subject}</span>
        </>
      }
      note={
        <>
          {next === null ? null : <span className="block text-text">{`Next: ${next}`}</span>}
          {`Started by ${run.started_by.display_name ?? 'unknown'}: ${run.reason}. Last step marked by ${run.last_by.display_name ?? 'unknown'}.`}
        </>
      }
      status={
        next === null ? (
          <Pill tone="ok">Finished</Pill>
        ) : (
          <Pill tone="info">{`Step ${String(run.steps_done + 1)} of ${String(run.step_count)}`}</Pill>
        )
      }
      actions={
        next === null ? undefined : (
          <Button
            variant={first ? 'primary' : 'secondary'}
            disabled={step.isPending}
            onClick={() => {
              step.mutate();
            }}
          >
            Mark this step done
          </Button>
        )
      }
    >
      {step.error === null ? null : (
        <p role="alert" className="text-sm font-medium text-err">
          {step.error.message}
        </p>
      )}
    </Row>
  );
}
