import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useParams } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button, ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { useToasts } from '../../ui/toasts';
import { isLive, optionsKey, runQuery, runsKey, stopRun, type RunDetail } from './api';
import { ClassLimits, QueueNotice, RunResults } from './ClassResults';
import { Artefacts, GpuReadings, JobSpecification, RunFacts, TrainingProgress } from './RunDetails';
import { ClusterNotice, templateLabels } from './RunState';

function StopButton({ run }: { run: RunDetail }) {
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const waiting = run.state === 'waiting';
  const stop = useMutation({
    mutationFn: () => stopRun(run.id),
    onSuccess: async () => {
      show(
        waiting ? `${run.name} left the class queue.` : `Stopped ${run.name}. Checkpoints written so far are kept.`,
        'ok',
      );
      await queryClient.invalidateQueries({ queryKey: runsKey });
      await queryClient.invalidateQueries({ queryKey: optionsKey });
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });
  return (
    <Button
      disabled={stop.isPending}
      onClick={() => {
        stop.mutate();
      }}
    >
      {stop.isPending ? 'Stopping' : waiting ? 'Leave the queue' : 'Stop and keep checkpoints'}
    </Button>
  );
}

export default function RunPage() {
  const { id = '' } = useParams();
  const run = useQuery(runQuery(id));
  return (
    <QueryStatus query={run} loading="Loading the run" failure="The run could not be loaded">
      {(detail) => {
        const classRun = detail.booking_id === null && detail.engine === 'standard';
        return (
          <div className="flex flex-col gap-4">
            <PageHead
              title={detail.name}
              subtitle={`${templateLabels[detail.template]} on ${detail.base_model} · dataset ${detail.dataset}`}
              actions={
                <>
                  {isLive(detail.state) ? <StopButton run={detail} /> : null}
                  <ButtonLink to="/finetune">All runs</ButtonLink>
                </>
              }
            />
            {detail.cluster_reachable ? null : <ClusterNotice />}
            {detail.state === 'waiting' ? <QueueNotice place={detail.queue} /> : null}
            <RunFacts run={detail} />
            {classRun ? (
              <>
                <ClassLimits run={detail} />
                <RunResults report={detail.report} />
                <Artefacts artefacts={detail.artefacts} />
              </>
            ) : (
              <>
                <div className="grid grid-cols-[repeat(auto-fit,minmax(380px,1fr))] gap-4">
                  {detail.engine === 'aidaptiv' ? (
                    <TrainingProgress samples={detail.metrics} />
                  ) : (
                    <GpuReadings samples={detail.metrics} />
                  )}
                  <Artefacts artefacts={detail.artefacts} />
                </div>
                <JobSpecification run={detail} />
              </>
            )}
          </div>
        );
      }}
    </QueryStatus>
  );
}
