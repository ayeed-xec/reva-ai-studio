import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button, ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { useToasts } from '../../ui/toasts';
import { decideWindow, windowRequestsKey, windowRequestsQuery, type WindowRequest } from './api';
import { span } from './labels';

interface Decision {
  request: WindowRequest;
  approve: boolean;
}

export default function WholeGpuApprovalsPage() {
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
    <>
      <PageHead
        title="Whole-GPU requests"
        subtitle="Researchers ask for night and weekend time on more than one GPU share. Approve or decline each request; every decision is recorded with your name."
      />
      <QueryStatus query={requests} loading="Loading the requests" failure="The requests could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <EmptyState
              title="No requests are waiting"
              detail="New requests appear here. Meanwhile you can check what the GPUs are doing on the allocation page."
              action={<ButtonLink to="/admin/allocation">Open GPU allocation</ButtonLink>}
            />
          ) : (
            <Table
              caption="Whole-GPU requests waiting for a decision"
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
    </>
  );
}
