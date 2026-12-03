import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { Table } from '../../ui/Table';
import { useToasts } from '../../ui/toasts';
import { decideStorage, storageRequestsKey, storageRequestsQuery, type StorageRequest } from './api';

const GIB = 1024 ** 3;

function gigabytes(bytes: number) {
  return `${(bytes / GIB).toFixed(1)} GB`;
}

interface Decision {
  request: StorageRequest;
  approve: boolean;
}

export function StorageRequests() {
  const requests = useQuery(storageRequestsQuery);
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const decide = useMutation({
    mutationFn: ({ request, approve }: Decision) => decideStorage(request.id, approve),
    onSuccess: async (_, { request, approve }) => {
      show(
        approve
          ? `${request.person} now has ${String(request.requested_gib)} GB more dataset storage.`
          : `Declined ${request.person}'s storage request.`,
        'ok',
      );
      await queryClient.invalidateQueries({ queryKey: storageRequestsKey });
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });

  return (
    <section aria-labelledby="storage-requests" className="grid gap-3">
      <div>
        <h2 id="storage-requests" className="text-base font-semibold text-ink">
          Dataset storage
        </h2>
        <p className="text-sm text-muted">
          People ask for more room for their datasets than their usual limit. Approving adds the amount they asked for.
        </p>
      </div>
      <QueryStatus query={requests} loading="Loading the requests" failure="The requests could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <p className="text-sm text-muted">No storage requests are waiting.</p>
          ) : (
            <Table
              caption="Dataset storage requests waiting for a decision"
              rows={list}
              rowKey={(request) => request.id}
              columns={[
                { header: 'Person', cell: (request) => request.person },
                { header: 'Asks for', cell: (request) => `${String(request.requested_gib)} GB more` },
                {
                  header: 'Uses now',
                  cell: (request) => `${gigabytes(request.used_bytes)} of ${gigabytes(request.limit_bytes)}`,
                },
                { header: 'What it is for', cell: (request) => request.reason },
                {
                  header: 'Decision',
                  cell: (request) => (
                    <div className="flex gap-2">
                      <Button
                        variant="primary"
                        disabled={decide.isPending}
                        aria-label={`Approve ${request.person}'s storage request`}
                        onClick={() => {
                          decide.mutate({ request, approve: true });
                        }}
                      >
                        Approve
                      </Button>
                      <Button
                        disabled={decide.isPending}
                        aria-label={`Decline ${request.person}'s storage request`}
                        onClick={() => {
                          decide.mutate({ request, approve: false });
                        }}
                      >
                        Decline
                      </Button>
                    </div>
                  ),
                },
              ]}
            />
          )
        }
      </QueryStatus>
    </section>
  );
}
