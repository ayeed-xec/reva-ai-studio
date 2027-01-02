import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { Button } from '../../ui/Button';
import { useToasts } from '../../ui/toasts';
import { decideStorage, storageRequestsKey, storageRequestsQuery, type StorageRequest } from './api';
import { RequestCard, RequestList, RequestSection } from './RequestSection';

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
    <RequestSection
      id="storage-requests"
      title="Dataset storage"
      query={requests}
      waiting={requests.data?.length}
      lead="More room than the usual limit. Approving adds the amount asked for."
    >
      {(list) => (
        <RequestList label="Dataset storage requests waiting for a decision">
          {list.map((request, place) => (
            <RequestCard
              key={request.id}
              person={request.person}
              about={`Uses ${gigabytes(request.used_bytes)} of ${gigabytes(request.limit_bytes)} now`}
              ask={`${String(request.requested_gib)} GB more`}
              reason={request.reason}
              actions={
                <>
                  <Button
                    disabled={decide.isPending}
                    aria-label={`Decline ${request.person}'s storage request`}
                    onClick={() => {
                      decide.mutate({ request, approve: false });
                    }}
                  >
                    Decline
                  </Button>
                  <Button
                    variant={place === 0 ? 'primary' : 'secondary'}
                    disabled={decide.isPending}
                    aria-label={`Approve ${request.person}'s storage request`}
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
