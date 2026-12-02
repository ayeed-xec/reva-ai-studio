import { QueryStatus } from '../../shell/QueryStatus';
import { Button } from '../../ui/Button';
import { PageHead } from '../../ui/PageHead';
import { AllocationView } from './AllocationView';
import { useAllocation } from './useAllocation';

export default function AllocationPage() {
  const { allocation, release, lend, timeRules, reconcile } = useAllocation();
  return (
    <>
      <PageHead
        title="GPU allocation"
        subtitle="Who holds each slice now, today's bookings, the standby queue, and anything on the cluster that the studio did not book."
        actions={
          <>
            <Button
              disabled={timeRules.isPending}
              onClick={() => {
                timeRules.mutate();
              }}
            >
              Apply time rules now
            </Button>
            <Button
              disabled={reconcile.isPending}
              onClick={() => {
                reconcile.mutate();
              }}
            >
              Check against the cluster
            </Button>
          </>
        }
      />
      <QueryStatus
        query={allocation}
        loading="Loading the GPU allocation"
        failure="The GPU allocation could not be loaded"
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
