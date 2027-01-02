import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useNavigate, useSearchParams } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { EmptyState } from '../../ui/states';
import { useToasts } from '../../ui/toasts';
import { optionsKey, runOptionsQuery, runsKey, startRun, submitClassRun, type ClassRun, type NewRun } from './api';
import { ClassRunForm } from './ClassRunForm';
import { NewRunForm } from './NewRunForm';

const back = <ButtonLink to="/finetune">Back to your runs</ButtonLink>;

export default function NewRunPage() {
  const options = useQuery(runOptionsQuery);
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const [params] = useSearchParams();
  const show = useToasts((state) => state.show);
  const opened = async (id: string) => {
    await queryClient.invalidateQueries({ queryKey: runsKey });
    await queryClient.invalidateQueries({ queryKey: optionsKey });
    await navigate(`/finetune/runs/${id}`);
  };
  const start = useMutation({
    mutationFn: startRun,
    onSuccess: async (id, run: NewRun) => {
      show(
        run.engine === 'aidaptiv'
          ? `Queued ${run.name} on aiDAPTIV. It starts when a GPU share is free.`
          : `Started ${run.name}. It runs until it finishes or the booking ends.`,
        'ok',
      );
      await opened(id);
    },
  });
  const join = useMutation({
    mutationFn: submitClassRun,
    onSuccess: async (id, run: ClassRun) => {
      show(`${run.name} joined the class queue. Its page shows when it should start.`, 'ok');
      await opened(id);
    },
  });

  return (
    <>
      <PageHead
        title="New fine-tune run"
        subtitle={
          options.data?.scope === 'research'
            ? 'Choose a base model, your dataset and how to train.'
            : 'Choose a model and one of your datasets.'
        }
      />
      <QueryStatus query={options} loading="Loading your fine-tune choices" failure="Your fine-tune choices could not be loaded">
        {(choices) => {
          if (choices.class !== null) {
            return (
              <ClassRunForm
                options={choices.class}
                starting={join.isPending}
                failure={join.error?.message}
                onStart={(run) => {
                  join.mutate(run);
                }}
              />
            );
          }
          if (choices.scope === 'student') {
            return (
              <EmptyState
                title="Class fine-tuning is not set up yet"
                detail="The class GPU is not open for fine-tuning on this server. Ask the AI Lab administrators to turn it on."
                action={back}
              />
            );
          }
          return choices.bookings.length === 0 && choices.aidaptiv === null ? (
            <EmptyState
              title="You have no booking to run in"
              detail="Research fine-tune runs start only inside a GPU booking you hold. Book a GPU share, check in when it starts, then come back here."
              action={
                <ButtonLink to="/research" variant="primary">
                  Book a GPU
                </ButtonLink>
              }
            />
          ) : (
            <NewRunForm
              options={choices}
              bookings={choices.bookings}
              continueFrom={params.get('continue') ?? undefined}
              starting={start.isPending}
              failure={start.error?.message}
              onStart={(run) => {
                start.mutate(run);
              }}
            />
          );
        }}
      </QueryStatus>
    </>
  );
}
