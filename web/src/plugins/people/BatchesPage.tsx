import { useQuery } from '@tanstack/react-query';
import { QueryStatus } from '../../shell/QueryStatus';
import { PageHead } from '../../ui/PageHead';
import { EmptyState } from '../../ui/states';
import { cohortsQuery } from './api';
import { CohortTable } from './CohortTable';
import { NewBatchForm } from './NewBatchForm';

export default function BatchesPage() {
  const cohorts = useQuery(cohortsQuery);
  return (
    <>
      <PageHead title="Batches" subtitle="Each batch, how many students it has and the faculty who teach it." />
      <NewBatchForm />
      <QueryStatus query={cohorts} loading="Loading the batches" failure="The batches could not be loaded">
        {(list) =>
          list.length === 0 ? (
            <EmptyState title="No batches yet" detail="Create a batch above, then import its class list." />
          ) : (
            <CohortTable caption="Batches" cohorts={list} linkTo={(cohort) => `/admin/batches/${cohort.id}`} />
          )
        }
      </QueryStatus>
    </>
  );
}
