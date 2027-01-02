import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { Button } from '../../ui/Button';
import { useToasts } from '../../ui/toasts';
import { decideWindow, windowRequestsKey, windowRequestsQuery, type WindowRequest } from './api';
import { moment } from './batchDates';
import { RequestCard, RequestList, RequestSection } from './RequestSection';

interface Decision {
  request: WindowRequest;
  approve: boolean;
}

function span(startsAt: string, endsAt: string) {
  return `${moment(startsAt)} to ${moment(endsAt)}`;
}

export function WholeGpuRequests() {
  const requests = useQuery(windowRequestsQuery);
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const decide = useMutation({
    mutationFn: ({ request, approve }: Decision) => decideWindow(request.id, approve),
    onSuccess: async (_, { request, approve }) => {
      show(
        approve
          ? `Approved ${request.requester}'s window, ${span(request.starts_at, request.ends_at)}.`
          : `Declined ${request.requester}'s window.`,
        'ok',
      );
      await queryClient.invalidateQueries({ queryKey: windowRequestsKey });
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });

  return (
    <RequestSection
      id="whole-gpu-requests"
      title="Whole-GPU time"
      query={requests}
      waiting={requests.data?.length}
      lead="Night and weekend time on more than one GPU share. Every decision is recorded with your name."
    >
      {(list) => (
        <RequestList label="Whole-GPU time requests waiting for a decision">
          {list.map((request, place) => (
            <RequestCard
              key={request.id}
              person={request.requester}
              about={span(request.starts_at, request.ends_at)}
              ask={request.gpu_shares === 1 ? '1 GPU share' : `${String(request.gpu_shares)} GPU shares`}
              reason={request.reason}
              actions={
                <>
                  <Button
                    disabled={decide.isPending}
                    aria-label={`Decline ${request.requester}'s window`}
                    onClick={() => {
                      decide.mutate({ request, approve: false });
                    }}
                  >
                    Decline
                  </Button>
                  <Button
                    variant={place === 0 ? 'primary' : 'secondary'}
                    disabled={decide.isPending}
                    aria-label={`Approve ${request.requester}'s window`}
                    onClick={() => {
                      decide.mutate({ request, approve: true });
                    }}
                  >
                    Approve
                  </Button>
                </>
              }
            />
          ))}
        </RequestList>
      )}
    </RequestSection>
  );
}
