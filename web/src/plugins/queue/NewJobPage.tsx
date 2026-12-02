import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useNavigate } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { PageHead } from '../../ui/PageHead';
import { useToasts } from '../../ui/toasts';
import { boardKey, boardQuery, submitJob, type NewJob } from './api';
import { NewJobForm } from './NewJobForm';

export default function NewJobPage() {
  const board = useQuery(boardQuery);
  const queryClient = useQueryClient();
  const navigate = useNavigate();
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
        subtitle="Give the job a name and the command that starts it. It waits in the queue and starts on its own when a GPU share is free."
      />
      <QueryStatus query={board} loading="Loading the job choices" failure="The job choices could not be loaded">
        {(choices) => (
          <NewJobForm
            board={choices}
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
