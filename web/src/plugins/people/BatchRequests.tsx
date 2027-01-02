import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { Button, ButtonLink } from '../../ui/Button';
import { useToasts } from '../../ui/toasts';
import { batchRequestsQuery, decideBatchRequest, type BatchRequest } from './api';
import { dayOf } from './gpuHours';
import { RequestCard, RequestList, RequestSection } from './RequestSection';

export function BatchRequests() {
  const requests = useQuery(batchRequestsQuery);
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const decide = useMutation({
    mutationFn: ({ request, added }: { request: BatchRequest; added: boolean }) => decideBatchRequest(request.id, added),
    onSuccess: async (_, { request, added }) => {
      show(
        added ? `Marked ${request.person_name} as added to a batch.` : `Closed ${request.person_name}'s request.`,
        'ok',
      );
      await queryClient.invalidateQueries({ queryKey: batchRequestsQuery.queryKey });
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });
  return (
    <RequestSection
      id="batch-requests"
      title="Teachers without a batch"
      query={requests}
      waiting={requests.data?.length}
      lead="Add the teacher on the batch's page first, then mark the request as added."
    >
      {(list) => (
        <RequestList label="Teachers asking to be added to a batch">
          {list.map((request, place) => (
            <RequestCard
              key={request.id}
              person={request.person_name}
              about={`${request.email === null ? '' : `${request.email}, `}asked on ${dayOf(request.requested_at)}`}
              ask="Wants to be added to a batch"
              reason={request.note}
              actions={
                <>
                  <ButtonLink to="/admin/batches">Open batches</ButtonLink>
                  <Button
                    disabled={decide.isPending}
                    aria-label={`Close ${request.person_name}'s request`}
                    onClick={() => {
                      decide.mutate({ request, added: false });
                    }}
                  >
                    Close
                  </Button>
                  <Button
                    variant={place === 0 ? 'primary' : 'secondary'}
                    disabled={decide.isPending}
                    aria-label={`Mark ${request.person_name} as added`}
                    onClick={() => {
                      decide.mutate({ request, added: true });
                    }}
                  >
                    Added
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
