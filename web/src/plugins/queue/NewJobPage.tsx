import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useNavigate, useSearchParams } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { PageHead } from '../../ui/PageHead';
import { useToasts } from '../../ui/toasts';
import { boardKey, boardQuery, submitJob, type NewJob } from './api';
import { NewJobForm } from './NewJobForm';

export default function NewJobPage() {
  const board = useQuery(boardQuery);
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const [params] = useSearchParams();
  const from = board.data?.jobs.find((job) => job.id === params.get('from'));
  const show = useToasts((state) => state.show);
  const submit = useMutation({
    mutationFn: submitJob,
    onSuccess: async (_, job: NewJob) => {
      show(`Queued ${job.name}. It starts when a GPU share is free.`, 'ok');
      await queryClient.invalidateQueries({ queryKey: boardKey });
      await navigate('/experiments');
    },
  });

  return (
    <>
      <PageHead
        title="Queue a training job"
        subtitle={
          from === undefined
            ? 'Name the job and give the command that starts it.'
            : `Based on ${from.name}. It keeps the same checkpoint folder, so your script can carry on from it.`
        }
      />
      <QueryStatus query={board} loading="Loading the job choices" failure="The job choices could not be loaded">
        {(choices) => (
          <NewJobForm
            key={from?.id ?? 'new'}
            board={choices}
            from={from}
            submitting={submit.isPending}
            failure={submit.error?.message}
            onSubmit={(job) => {
              submit.mutate(job);
            }}
          />
        )}
      </QueryStatus>
    </>
  );
}
