import { useMutation, useQuery, useQueryClient } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { Button, ButtonLink } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { Pill } from '../../ui/Pill';
import { Table } from '../../ui/Table';
import { EmptyState } from '../../ui/states';
import { useToasts } from '../../ui/toasts';
import { endorseGrantRequest, endorsementsQuery, type ComputeRequest } from './api';
import { dayOf, hoursCount, shareName } from './gpuHours';

function EndorseButton({ request }: { request: ComputeRequest }) {
  const queryClient = useQueryClient();
  const show = useToasts((state) => state.show);
  const endorse = useMutation({
    mutationFn: () => endorseGrantRequest(request.id),
    onSuccess: async () => {
      await queryClient.invalidateQueries({ queryKey: endorsementsQuery.queryKey });
      show(`You support ${request.student_name}'s request. The AI Lab administrators decide next.`, 'ok');
    },
    onError: (error) => {
      show(error.message, 'err');
    },
  });
  if (request.status === 'endorsed') {
    return <Pill tone="ok">You support this</Pill>;
  }
  return (
    <Button
      variant="primary"
      disabled={endorse.isPending}
      aria-label={`Support ${request.student_name}'s request`}
      onClick={() => {
        endorse.mutate();
      }}
    >
      {endorse.isPending ? 'Saving' : 'Support this request'}
    </Button>
  );
}

export default function EndorseHoursPage() {
  const requests = useQuery(endorsementsQuery);
  return (
    <>
      <PageHead
        title="GPU time requests"
        subtitle="Students in your classes who asked for GPU hours. If you think a student needs the time, press Support this request. The AI Lab administrators then decide how many hours to give."
      />
      <div className="mt-4">
        <QueryStatus query={requests} loading="Loading requests" failure="The requests could not be loaded">
          {(list) =>
            list.length === 0 ? (
              <EmptyState
                title="No requests are waiting"
                detail="When a student in one of your classes asks for GPU hours, the request appears here for you to support."
                action={<ButtonLink to="/batches">See my classes</ButtonLink>}
              />
            ) : (
              <Table
                caption="Requests for GPU hours from your students"
                rows={list}
                rowKey={(request) => request.id}
                columns={[
                  { header: 'Student', cell: (request) => request.student_name },
                  { header: 'Class', cell: (request) => request.batch ?? 'Not in a class' },
                  { header: 'Asked on', cell: (request) => dayOf(request.requested_at) },
                  { header: 'Hours', cell: (request) => hoursCount(request.hours), numeric: true },
                  { header: 'GPU share', cell: (request) => shareName(request.slice_gb) },
                  { header: 'What for', cell: (request) => request.reason },
                  { header: 'Your answer', cell: (request) => <EndorseButton request={request} /> },
                ]}
              />
            )
          }
        </QueryStatus>
      </div>
    </>
  );
}
