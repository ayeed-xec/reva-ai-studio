import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button, ButtonLink } from '../../ui/Button';
import { Table } from '../../ui/Table';
import { useToasts } from '../../ui/toasts';
import { batchRequestsQuery, decideBatchRequest, type BatchRequest } from './api';
import { dayOf } from './gpuHours';
import { NothingWaiting, RequestSection } from './RequestSection';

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
      waiting={requests.data?.length}
      lead="Faculty who are not in a batch yet ask to be added. Add them as a teacher on the batch's page, then mark the request done."
    >
      <QueryStatus query={requests} loading="Loading the requests" failure="The requests could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <NothingWaiting what="batch requests" />
          ) : (
            <Table
              caption="Teachers asking to be added to a batch"
              rows={list}
              rowKey={(request) => request.id}
              columns={[
                {
                  header: 'Person',
                  cell: (request) => (request.email === null ? request.person_name : `${request.person_name} (${request.email})`),
                },
                { header: 'Asked on', cell: (request) => dayOf(request.requested_at) },
                { header: 'Message', cell: (request) => request.note },
                {
                  header: 'Decision',
                  cell: (request) => (
                    <div className="flex flex-wrap gap-2">
                      <ButtonLink to="/admin/batches">Open batches</ButtonLink>
                      <Button
                        variant="primary"
                        disabled={decide.isPending}
                        aria-label={`Mark ${request.person_name} as added`}
                        onClick={() => {
                          decide.mutate({ request, added: true });
                        }}
                      >
                        Added
                      </Button>
                      <Button
                        disabled={decide.isPending}
                        aria-label={`Close ${request.person_name}'s request`}
                        onClick={() => {
                          decide.mutate({ request, added: false });
                        }}
                      >
                        Close
                      </Button>
                    </div>
                  ),
                },
              ]}
            />
          )
        }
      </QueryStatus>
    </RequestSection>
  );
}
