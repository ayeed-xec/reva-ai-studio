import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useParams } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { ConfirmButton } from '../../ui/Dialog';
import { PageHead } from '../../ui/PageHead';
import { SplitLayout } from '../../ui/SplitLayout';
import { useToasts } from '../../ui/toasts';
import { isLive, optionsKey, runQuery, runsKey, stopRun, type RunDetail } from './api';
import { ClassLimits, QueueNotice, RunResults } from './ClassResults';
import { Artefacts, GpuReadings, JobSpecification, RunFacts, TrainingProgress } from './RunDetails';
import { ClusterNotice, RunStatePill, templateLabels } from './RunState';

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
    <ConfirmButton
      disabled={stop.isPending}
      title={waiting ? `Leave the queue with ${run.name}?` : `Stop ${run.name}?`}
      detail={
        waiting
          ? 'The run loses its place. To train it later, start a new run.'
          : 'Training ends now. Checkpoints written so far are kept.'
      }
      confirm={waiting ? 'Leave now' : 'Stop the run'}
      danger
      onConfirm={() => {
        stop.mutate();
      }}
    >
      {stop.isPending ? 'Stopping' : waiting ? 'Leave the queue' : 'Stop and keep checkpoints'}
    </ConfirmButton>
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
          <>
            <PageHead
              title={detail.name}
              subtitle={`${templateLabels[detail.template]} on ${detail.base_model}`}
              actions={
                <>
                  {isLive(detail.state) ? <StopButton run={detail} /> : null}
                  {detail.state === 'succeeded' && detail.booking_id !== null && detail.template !== 'full' ? (
                    <ButtonLink to={`/finetune/new?continue=${detail.id}`}>Train it further</ButtonLink>
                  ) : null}
                  <ButtonLink to="/finetune">All runs</ButtonLink>
                </>
              }
            />
            {detail.cluster_reachable ? null : <ClusterNotice />}
            {detail.state === 'waiting' ? <QueueNotice place={detail.queue} /> : null}
            <SplitLayout aside={<RunFacts run={detail}>{classRun ? <ClassLimits run={detail} /> : null}</RunFacts>}>
              <div className="flex flex-wrap items-center gap-3">
                <RunStatePill state={detail.state} />
                {detail.outcome === null ? null : <p className="text-sm text-text">{detail.outcome}</p>}
              </div>
              {classRun ? (
                <RunResults report={detail.report} />
              ) : detail.engine === 'aidaptiv' ? (
                <TrainingProgress samples={detail.metrics} live={isLive(detail.state)} />
              ) : (
                <GpuReadings samples={detail.metrics} live={isLive(detail.state)} />
              )}
              <Artefacts artefacts={detail.artefacts} live={isLive(detail.state)} />
              {classRun ? null : <JobSpecification run={detail} />}
            </SplitLayout>
          </>
        );
      }}
    </QueryStatus>
  );
}
