import { useQuery, type UseQueryResult } from '@tanstack/react-query';
import { useRights } from '../../shell/useRights';
import { PageHead } from '../../ui/PageHead';
import { EmptyState, LoadingState } from '../../ui/states';
import { approvalsQuery, batchRequestsQuery, modelRequestsQuery, storageRequestsQuery, windowRequestsQuery } from './api';
import { BatchRequests } from './BatchRequests';
import { isOpen } from './gpuHours';
import { DecidedGpuHours, GpuHourRequests } from './GpuHourRequests';
import { ModelRequests } from './ModelRequests';
import { needsAdmin } from './modelStates';
import { notServedHere } from './RequestSection';
import { StorageRequests } from './StorageRequests';
import { WholeGpuRequests } from './WholeGpuRequests';

interface Kind {
  name: string;
  query: Pick<UseQueryResult, 'isPending' | 'isSuccess' | 'error'>;
  waiting: number | undefined;
}

function Inbox({ kinds }: { kinds: readonly Kind[] }) {
  const served = kinds.filter((kind) => !notServedHere(kind.query.error));
  if (served.some((kind) => kind.query.isPending)) {
    return <LoadingState label="Loading the requests" />;
  }
  const clear = served.filter((kind) => kind.query.isSuccess && kind.waiting === 0).map((kind) => kind.name);
  if (clear.length === 0) {
    return null;
  }
  if (clear.length === served.length) {
    return (
      <EmptyState title="Nothing is waiting for you" detail={`New requests appear here. Checked: ${clear.join(', ')}.`} />
    );
  }
  return <p className="text-sm text-muted">{`Nothing waiting: ${clear.join(', ')}.`}</p>;
}

export default function RequestsPage() {
  const rights = useRights();
  const decides = {
    windows: rights.everywhere('queue.approve_window'),
    storage: rights.everywhere('datasets.oversee'),
    models: rights.everywhere('models.review'),
    batches: rights.everywhere('people.manage_cohorts'),
  };
  const hours = useQuery(approvalsQuery);
  const windows = useQuery({ ...windowRequestsQuery, enabled: decides.windows });
  const storage = useQuery({ ...storageRequestsQuery, enabled: decides.storage });
  const models = useQuery({ ...modelRequestsQuery, enabled: decides.models });
  const batches = useQuery({ ...batchRequestsQuery, enabled: decides.batches });
  const modelsWait = models.data?.some(needsAdmin) ?? false;
  const kinds: Kind[] = [
    { name: 'GPU hours', query: hours, waiting: hours.data?.filter(isOpen).length },
    ...(decides.windows ? [{ name: 'whole-GPU time', query: windows, waiting: windows.data?.length }] : []),
    ...(decides.storage ? [{ name: 'dataset storage', query: storage, waiting: storage.data?.length }] : []),
    ...(decides.models ? [{ name: 'models to share', query: models, waiting: models.data?.filter(needsAdmin).length }] : []),
    ...(decides.batches ? [{ name: 'teachers without a batch', query: batches, waiting: batches.data?.length }] : []),
  ];
  return (
    <>
      <PageHead title="Approvals" subtitle="Requests that need your decision." />
      <div className="flex flex-col gap-12">
        <GpuHourRequests />
        {decides.windows ? <WholeGpuRequests /> : null}
        {decides.storage ? <StorageRequests /> : null}
        {decides.batches ? <BatchRequests /> : null}
        {decides.models && modelsWait ? <ModelRequests /> : null}
        <Inbox kinds={kinds} />
        {decides.models && !modelsWait ? <ModelRequests /> : null}
        <DecidedGpuHours />
      </div>
    </>
  );
}
