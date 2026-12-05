import { useRights } from '../../shell/useRights';
import { PageHead } from '../../ui/PageHead';
import { GpuHourRequests } from './GpuHourRequests';
import { ModelRequests } from './ModelRequests';
import { StorageRequests } from './StorageRequests';
import { WholeGpuRequests } from './WholeGpuRequests';

export default function RequestsPage() {
  const rights = useRights();
  return (
    <>
      <PageHead title="Requests to approve" subtitle="Everything people have asked for that needs your decision." />
      <div className="mt-4 grid gap-8">
        <GpuHourRequests />
        {rights.everywhere('queue.approve_window') ? <WholeGpuRequests /> : null}
        {rights.everywhere('datasets.oversee') ? <StorageRequests /> : null}
        {rights.everywhere('models.review') ? <ModelRequests /> : null}
      </div>
    </>
  );
}
