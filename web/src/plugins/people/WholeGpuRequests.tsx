import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button, ButtonLink } from '../../ui/Button';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { useToasts } from '../../ui/toasts';
import { decideWindow, windowRequestsKey, windowRequestsQuery, type WindowRequest } from './api';

interface Decision {
  request: WindowRequest;
  approve: boolean;
}

function span(startsAt: string, endsAt: string) {
  const format = (timestamp: string) =>
    new Date(timestamp).toLocaleString([], { weekday: 'short', hour: '2-digit', minute: '2-digit' });
  return `${format(startsAt)} to ${format(endsAt)}`;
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
    <section aria-labelledby="whole-gpu-requests" className="grid gap-3">
      <div>
        <h2 id="whole-gpu-requests" className="text-base font-semibold text-ink">
          Whole-GPU time
        </h2>
        <p className="text-sm text-muted">
          Researchers ask for night and weekend time on more than one GPU share. Approve or decline each request; every
          decision is recorded with your name.
        </p>
      </div>
      <QueryStatus query={requests} loading="Loading the requests" failure="The requests could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <EmptyState
              title="No requests are waiting"
              detail="New requests appear here. Meanwhile you can check what the GPUs are doing on the allocation page."
              action={<ButtonLink to="/admin/allocation">Open GPU bookings</ButtonLink>}
            />
          ) : (
            <Table
              caption="Whole-GPU time requests waiting for a decision"
              rows={list}
              rowKey={(request) => request.id}
              columns={[
                { header: 'Researcher', cell: (request) => request.requester },
                { header: 'When', cell: (request) => span(request.starts_at, request.ends_at) },
                { header: 'GPU shares', cell: (request) => String(request.gpu_shares) },
                { header: 'What it is for', cell: (request) => request.reason },
                {
                  header: 'Decision',
                  cell: (request) => (
                    <div className="flex gap-2">
                      <Button
                        variant="primary"
                        disabled={decide.isPending}
                        aria-label={`Approve ${request.requester}'s window`}
                        onClick={() => {
                          decide.mutate({ request, approve: true });
                        }}
                      >
                        Approve
                      </Button>
                      <Button
                        disabled={decide.isPending}
                        aria-label={`Decline ${request.requester}'s window`}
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
