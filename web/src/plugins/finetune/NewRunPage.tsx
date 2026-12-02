import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { useNavigate } from 'react-router';
import { QueryStatus } from '../../shell/QueryStatus';
import { ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { EmptyState } from '../../ui/states';
import { useToasts } from '../../ui/toasts';
import { runOptionsQuery, runsKey, startRun, type NewRun } from './api';
import { NewRunForm } from './NewRunForm';

export default function NewRunPage() {
  const options = useQuery(runOptionsQuery);
  const queryClient = useQueryClient();
  const navigate = useNavigate();
  const show = useToasts((state) => state.show);
  const start = useMutation({
    mutationFn: startRun,
    onSuccess: async (id, run: NewRun) => {
      show(`Started ${run.name}. It runs until it finishes or the booking ends.`, 'ok');
      await queryClient.invalidateQueries({ queryKey: runsKey });
      await navigate(`/finetune/runs/${id}`);
    },
  });

  return (
    <>
      <PageHead
        title="New fine-tune run"
        subtitle="Choose a booking, a template and a base model. The run starts on the booked slice straight away."
      />
      <QueryStatus query={options} loading="Loading your bookings and models" failure="Your bookings could not be loaded">
        {(choices) => {
          const bookings = choices.bookings.filter((booking) => booking.allowed);
          return bookings.length === 0 ? (
            <EmptyState
              title="You have no booking to run in"
              detail={
                choices.scope === 'student'
                  ? `Fine-tune runs start only inside a GPU booking you hold. Book a ${String(choices.student_limits.slice_memory_gib)} GB slice, then start the run once the booking begins.`
                  : 'Fine-tune runs start only inside a GPU booking you hold. Book a slice, then start the run once the booking begins.'
              }
              action={<ButtonLink to="/finetune">Back to your runs</ButtonLink>}
            />
          ) : (
            <NewRunForm
              options={choices}
              bookings={bookings}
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
