import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { UpdatedAgo } from '../../ui/UpdatedAgo';
import { AllocationView } from './AllocationView';
import { useAllocation } from './useAllocation';

export default function AllocationPage() {
  const { allocation, release, lend, timeRules, reconcile } = useAllocation();
  return (
    <>
      <PageHead
        title="GPU bookings"
        subtitle="Who holds each GPU share now, today's bookings, the standby queue, and anything on the cluster that the studio did not book."
        actions={
          <>
            <UpdatedAgo at={allocation.dataUpdatedAt} />
            <Button
              title="Ends bookings whose time is up and starts the next booking on each GPU share, without waiting for the regular check."
              disabled={timeRules.isPending}
              onClick={() => {
                timeRules.mutate();
              }}
            >
              End expired bookings now
            </Button>
            <Button
              disabled={reconcile.isPending}
              onClick={() => {
                reconcile.mutate();
              }}
            >
              Compare with what is running
            </Button>
          </>
        }
      />
      <QueryStatus
        query={allocation}
        loading="Loading the GPU bookings"
        failure="The GPU bookings could not be loaded"
      >
        {(data) => (
          <AllocationView
            allocation={data}
            busy={release.isPending || lend.isPending}
            onRelease={(id) => {
              release.mutate(id);
            }}
            onLend={(lender, enabled) => {
              lend.mutate({ lender, enabled });
            }}
          />
        )}
      </QueryStatus>
    </>
  );
}
