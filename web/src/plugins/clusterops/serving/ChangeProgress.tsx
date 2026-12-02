import { useMutation, useQueryClient } from '@tanstack/react-query';
import { useEffect } from 'react';
import { Button } from '../../../ui/Button';
import { Panel } from '../../../ui/Panel';
import { Pill, type PillTone } from '../../../ui/Pill';
import { consoleKey, modelListKeys, stepChange, type ClusterServingChange, type ClusterServingMove } from '../api';

const nextStepAfter = 10 * 1000;

const kindWords: Record<ClusterServingChange['kind'], string> = {
  switch_model: 'Model switch',
  change_settings: 'Settings change',
  add_engine: 'New engine',
  remove_engine: 'Engine removal',
};

const stateWords: Record<ClusterServingChange['state'], { label: string; tone: PillTone }> = {
  running: { label: 'In progress', tone: 'info' },
  stopped: { label: 'Stopped', tone: 'err' },
  finished: { label: 'Finished', tone: 'ok' },
  closed: { label: 'Closed', tone: 'neutral' },
};

export function ChangeProgress({ change }: { change: ClusterServingChange }) {
  const queryClient = useQueryClient();
  const move = useMutation({
    mutationFn: (step: ClusterServingMove) => stepChange(change.id, step),
    onSuccess: async (after) => {
      if (after.state === 'finished') {
        await Promise.all(modelListKeys.map((queryKey) => queryClient.invalidateQueries({ queryKey })));
      }
      await queryClient.invalidateQueries({ queryKey: consoleKey });
    },
  });
  const shown = move.data ?? change;
  const running = shown.state === 'running';
  const { isPending, mutate } = move;

  useEffect(() => {
    if (!running || isPending) {
      return undefined;
    }
    const timer = setTimeout(() => {
      mutate('continue');
    }, nextStepAfter);
    return () => {
      clearTimeout(timer);
    };
  }, [running, isPending, mutate, shown.last_at, shown.note]);

  const state = stateWords[shown.state];
  return (
    <Panel title={`${kindWords[shown.kind]}: ${shown.engine}${shown.rolled_back ? ' (rolling back)' : ''}`}>
      <div className="flex flex-col gap-3">
        <p className="flex flex-wrap items-center gap-2 text-sm text-ink">
          <Pill tone={state.tone}>{state.label}</Pill>
          <span role="status">{shown.note}</span>
        </p>
        <ol className="flex flex-col gap-1 text-sm">
          {shown.steps.map((step, index) => (
            <li
              key={step.title}
              className={step.state === 'current' || step.state === 'stopped' ? 'font-semibold text-ink' : 'text-muted'}
            >
              {`${String(index + 1)}. ${step.title}`}
              {step.state === 'done' ? ' (done)' : step.state === 'stopped' ? ' (stopped here)' : ''}
            </li>
          ))}
        </ol>
        <p className="text-xs text-muted">{`Started by ${shown.started_by.display_name ?? 'unknown'}: ${shown.reason}`}</p>
        {running || shown.state === 'stopped' ? (
          <div className="flex flex-wrap gap-2">
            <Button
              variant="primary"
              disabled={isPending}
              onClick={() => {
                mutate('continue');
              }}
            >
              {isPending ? 'Working' : shown.state === 'stopped' ? 'Continue' : 'Check now'}
            </Button>
            {shown.state === 'stopped' ? (
              <>
                <Button
                  disabled={isPending}
                  onClick={() => {
                    mutate('roll_back');
                  }}
                >
                  Roll back
                </Button>
                <Button
                  disabled={isPending}
                  onClick={() => {
                    mutate('close');
                  }}
                >
                  Close without finishing
                </Button>
              </>
            ) : null}
          </div>
        ) : null}
        {running ? (
          <p className="text-xs text-muted">The next step runs by itself every 10 seconds while this page is open.</p>
        ) : null}
        {move.error === null ? null : (
          <p role="alert" className="text-sm font-medium text-err">
            {move.error.message}
          </p>
        )}
      </div>
    </Panel>
  );
}
